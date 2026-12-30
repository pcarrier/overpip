//! Serves the browser app and passes its calls through to Flower.
//!
//! `POST /api/{query|mutate|watch}/{method}` takes the method's arguments as a
//! JSON body and forwards them, with the caller's `Authorization` header, to
//! the `app` module of one Flower database. Flower's own HTTP allowlist and
//! authorization hook decide what the call may do; the gateway only pins the
//! database and module, so browsers reach nothing else, and holds no Flower
//! credentials. Watches stream back as server-sent events.
//!
//! Files Trunk names by content hash are cached for good; everything else,
//! the page included, revalidates, so a deploy shows up on the next load.
//!
//! `GET /api/turn` returns the ICE servers for voice chat: STUN, and TURN
//! with credentials that expire, derived from `TURN_SECRET` as the TURN REST
//! API scheme describes (coturn's `use-auth-secret`).

use std::env;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use axum::Router;
use axum::body::{Body, Bytes};
use axum::extract::{DefaultBodyLimit, Path, Request, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use hmac::{Hmac, KeyInit, Mac};
use serde_json::{Value, json};
use tower_http::services::{ServeDir, ServeFile};

#[derive(Clone)]
struct Flower {
    client: reqwest::Client,
    endpoint: String,
    database: String,
    turn: Arc<Turn>,
}

struct Turn {
    secret: Option<Vec<u8>>,
    turn_urls: Vec<String>,
    stun_urls: Vec<String>,
}

/// How long TURN credentials last: long enough for any call they start.
const TURN_TTL: Duration = Duration::from_secs(24 * 60 * 60);

fn list(name: &str, default: &str) -> Vec<String> {
    setting(name, default)
        .split(',')
        .map(str::trim)
        .filter(|url| !url.is_empty())
        .map(String::from)
        .collect()
}

fn setting(name: &str, default: &str) -> String {
    env::var(name).unwrap_or_else(|_| default.to_owned())
}

#[tokio::main]
async fn main() -> std::io::Result<()> {
    let flower = Flower {
        client: reqwest::Client::new(),
        endpoint: setting("FLOWER_ENDPOINT", "http://127.0.0.1:8188"),
        database: setting("FLOWER_DATABASE", "overpip"),
        turn: Arc::new(Turn {
            secret: env::var("TURN_SECRET")
                .ok()
                .map(|secret| secret.trim().as_bytes().to_vec())
                .filter(|secret| !secret.is_empty()),
            turn_urls: list(
                "TURN_URLS",
                "turn:turn.teeko.cc:3478?transport=udp,turn:turn.teeko.cc:3478?transport=tcp",
            ),
            stun_urls: list("STUN_URLS", "stun:ident.me,stun:tnedi.me"),
        }),
    };
    let dist = PathBuf::from(setting("OVERPIP_DIST", "web/dist"));
    let index = ServeFile::new(dist.join("index.html"));
    let site = Router::new()
        .route_service("/", index.clone())
        .route_service("/local", index.clone())
        .route_service("/online", index.clone())
        .route_service("/rules", index.clone())
        .route_service("/games/{id}", index)
        .fallback_service(ServeDir::new(&dist))
        .layer(middleware::from_fn(caching));
    let api = Router::new()
        .route("/turn", get(ice_servers))
        .route("/{kind}/{method}", post(call))
        .fallback(|| async { StatusCode::NOT_FOUND })
        .layer(DefaultBodyLimit::max(64 * 1024))
        .with_state(flower);
    let app = site.nest("/api", api);

    let address = format!(
        "{}:{}",
        setting("HOST", "127.0.0.1"),
        setting("PORT", "4280")
    );
    let listener = tokio::net::TcpListener::bind(&address).await?;
    println!("Overpip listening on http://{address}");
    axum::serve(listener, app)
        .with_graceful_shutdown(async { _ = tokio::signal::ctrl_c().await })
        .await
}

/// Whether Trunk named this file by its content: `name-<16 hex>.js`, `.css`
/// or `_bg.wasm` at the root.
fn hashed(path: &str) -> bool {
    let Some(name) = path.strip_prefix('/').filter(|name| !name.contains('/')) else {
        return false;
    };
    let Some((stem, extension)) = name.rsplit_once('.') else {
        return false;
    };
    let stem = match extension {
        "js" | "css" => stem,
        "wasm" => match stem.strip_suffix("_bg") {
            Some(stem) => stem,
            None => return false,
        },
        _ => return false,
    };
    stem.rsplit_once('-').is_some_and(|(_, hash)| {
        hash.len() == 16 && hash.bytes().all(|byte| byte.is_ascii_hexdigit())
    })
}

async fn caching(request: Request, next: Next) -> Response {
    let immutable = hashed(request.uri().path());
    let mut response = next.run(request).await;
    let policy = if immutable && response.status().is_success() {
        "public, max-age=31536000, immutable"
    } else {
        "no-cache"
    };
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static(policy));
    response
}

async fn ice_servers(State(flower): State<Flower>) -> Response {
    let turn = &flower.turn;
    let mut servers = vec![json!({ "urls": turn.stun_urls })];
    if let Some(secret) = &turn.secret {
        let expires = (SystemTime::now() + TURN_TTL)
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        let username = format!("{expires}:overpip");
        let mut mac = Hmac::<sha1::Sha1>::new_from_slice(secret).expect("HMAC takes any key");
        mac.update(username.as_bytes());
        let credential = BASE64.encode(mac.finalize().into_bytes());
        servers.push(json!({
            "urls": turn.turn_urls,
            "username": username,
            "credential": credential,
        }));
    }
    (
        [(header::CACHE_CONTROL, "no-store")],
        axum::Json(json!({ "iceServers": servers })),
    )
        .into_response()
}

async fn call(
    State(flower): State<Flower>,
    Path((kind, method)): Path<(String, String)>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    if method == "drop_passkey" || !matches!(kind.as_str(), "query" | "mutate" | "watch") {
        return StatusCode::NOT_FOUND.into_response();
    }
    let Ok(args) = serde_json::from_slice::<Value>(&body) else {
        return (StatusCode::BAD_REQUEST, "The body must be JSON arguments.").into_response();
    };
    let request = json!({ "db": flower.database, "module": "app", "name": method, "args": args });
    let mut forward = flower
        .client
        .post(format!("{}/v1/{kind}", flower.endpoint))
        .json(&request);
    if let Some(authorization) = headers.get(header::AUTHORIZATION) {
        forward = forward.header(header::AUTHORIZATION, authorization);
    }
    match forward.send().await {
        Ok(upstream) => {
            let mut response = Response::builder().status(upstream.status().as_u16());
            for name in [header::CONTENT_TYPE, header::CACHE_CONTROL] {
                if let Some(value) = upstream.headers().get(name.as_str()) {
                    response = response.header(name, value.as_bytes());
                }
            }
            response
                .body(Body::from_stream(upstream.bytes_stream()))
                .unwrap_or_else(|_| StatusCode::BAD_GATEWAY.into_response())
        }
        Err(_) => (StatusCode::BAD_GATEWAY, "Flower is unavailable.").into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::hashed;

    #[test]
    fn recognizes_trunk_hashed_files() {
        for path in [
            "/overpip-web-c5b048add0c08242.js",
            "/overpip-web-c5b048add0c08242_bg.wasm",
            "/style-a9ff2baf1850ae5e.css",
        ] {
            assert!(hashed(path), "{path}");
        }
        for path in [
            "/",
            "/index.html",
            "/favicon.ico",
            "/assets/favicon.svg",
            "/assets/app-c5b048add0c08242.js",
            "/overpip-web-c5b048add0c08242.wasm",
            "/style-a9ff2baf1850ae5.css",
            "/style-a9ff2baf1850ae5g.css",
        ] {
            assert!(!hashed(path), "{path}");
        }
    }
}
