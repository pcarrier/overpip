//! Calls and watches against the Flower module, through the gateway.
//!
//! The session token lives in local storage and travels as a bearer
//! credential. A watch streams a query's value as server-sent events: Flower
//! pushes a new snapshot whenever anything the query read changes.

use leptos::prelude::*;
use leptos::task::spawn_local;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::Value;
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::JsFuture;
use web_sys::{
    AbortController, AbortSignal, Headers, ReadableStreamDefaultReader, RequestCache, RequestInit,
    Response,
};

/// Local storage key of the session token; other tabs watch it to follow sign-ins.
pub const TOKEN_KEY: &str = "overpip.token";
const RECONNECT_MS: i32 = 2_000;

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct ApiError {
    pub code: String,
    pub message: String,
}

impl ApiError {
    pub fn new(code: &str, message: &str) -> ApiError {
        ApiError {
            code: code.into(),
            message: message.into(),
        }
    }

    fn unavailable() -> ApiError {
        ApiError::new("UNAVAILABLE", "Overpip is unreachable. Retrying…")
    }

    /// The session is unknown or over: the browser needs a new one.
    pub fn signed_out(&self) -> bool {
        self.code == "UNAUTHENTICATED" || self.message.contains("UNAUTHENTICATED")
    }
}

fn storage() -> Option<web_sys::Storage> {
    web_sys::window()?.local_storage().ok()?
}

pub fn stored_token() -> Option<String> {
    storage()?.get_item(TOKEN_KEY).ok()?
}

pub fn store_token(token: Option<&str>) {
    if let Some(storage) = storage() {
        _ = match token {
            Some(token) => storage.set_item(TOKEN_KEY, token),
            None => storage.remove_item(TOKEN_KEY),
        };
    }
}

/// POST to the gateway, signed in with `token` when given.
async fn send(
    kind: &str,
    method: &str,
    args: &Value,
    token: Option<String>,
    signal: Option<&AbortSignal>,
    keepalive: bool,
) -> Result<Response, ApiError> {
    let headers = Headers::new().map_err(|_| ApiError::unavailable())?;
    _ = headers.set("Content-Type", "application/json");
    if let Some(token) = token {
        _ = headers.set("Authorization", &format!("Bearer {token}"));
    }
    let init = RequestInit::new();
    init.set_method("POST");
    init.set_headers(&headers);
    init.set_body(&JsValue::from_str(&args.to_string()));
    init.set_signal(signal);
    if keepalive {
        // Outlives the page, for calls made as it closes.
        _ = js_sys::Reflect::set(&init, &"keepalive".into(), &JsValue::TRUE);
    }
    let window = web_sys::window().ok_or_else(ApiError::unavailable)?;
    let response =
        JsFuture::from(window.fetch_with_str_and_init(&format!("/api/{kind}/{method}"), &init))
            .await
            .map_err(|_| ApiError::unavailable())?;
    Ok(response.unchecked_into())
}

async fn text(response: &Response) -> Result<String, ApiError> {
    let promise = response.text().map_err(|_| ApiError::unavailable())?;
    JsFuture::from(promise)
        .await
        .ok()
        .and_then(|text| text.as_string())
        .ok_or_else(ApiError::unavailable)
}

#[derive(Deserialize)]
struct Envelope {
    ok: bool,
    #[serde(default)]
    value: Value,
    #[serde(default)]
    code: String,
    #[serde(default)]
    message: String,
}

fn decode<T: DeserializeOwned>(body: &str) -> Result<T, ApiError> {
    let envelope: Envelope = serde_json::from_str(body).map_err(|_| ApiError::unavailable())?;
    if !envelope.ok {
        return Err(ApiError {
            code: envelope.code,
            message: envelope.message,
        });
    }
    serde_json::from_value(envelope.value)
        .map_err(|error| ApiError::new("DECODE", &error.to_string()))
}

async fn call<T: DeserializeOwned>(
    kind: &str,
    method: &str,
    args: Value,
    token: Option<String>,
) -> Result<T, ApiError> {
    let response = send(kind, method, &args, token, None, false).await?;
    decode(&text(&response).await?)
}

/// Call a mutation with the current session.
pub async fn mutate<T: DeserializeOwned>(method: &str, args: Value) -> Result<T, ApiError> {
    mutate_as(method, args, stored_token()).await
}

/// Use the session captured before an asynchronous account action.
pub async fn mutate_as<T: DeserializeOwned>(
    method: &str,
    args: Value,
    token: Option<String>,
) -> Result<T, ApiError> {
    call("mutate", method, args, token).await
}

/// Call a public mutation without a session, so a stale one cannot get in the way.
pub async fn mutate_public<T: DeserializeOwned>(method: &str, args: Value) -> Result<T, ApiError> {
    call("mutate", method, args, None).await
}

/// Fire a mutation that may outlive the page, such as on `pagehide`, and
/// ignore its outcome.
pub fn mutate_keepalive(method: &'static str, args: Value) {
    let token = stored_token();
    spawn_local(async move {
        _ = send("mutate", method, &args, token, None, true).await;
    });
}

/// The ICE servers for voice chat, with TURN credentials that expire, as the
/// `RTCConfiguration` JSON the gateway hands out.
pub async fn ice_servers() -> Option<Value> {
    let init = RequestInit::new();
    init.set_cache(RequestCache::NoStore);
    let window = web_sys::window()?;
    let response: Response = JsFuture::from(window.fetch_with_str_and_init("/api/turn", &init))
        .await
        .ok()?
        .unchecked_into();
    if !response.ok() {
        return None;
    }
    serde_json::from_str(&text(&response).await.ok()?).ok()
}

pub async fn sleep(ms: i32) {
    let promise = js_sys::Promise::new(&mut |resolve, _| {
        if let Some(window) = web_sys::window() {
            _ = window.set_timeout_with_callback_and_timeout_and_arguments_0(&resolve, ms);
        }
    });
    _ = JsFuture::from(promise).await;
}

/// Ends its watch when dropped.
pub struct Watch(AbortController);

impl Drop for Watch {
    fn drop(&mut self) {
        self.0.abort();
    }
}

#[derive(Deserialize)]
struct Snapshot<T> {
    value: T,
}

/// Why a stream stopped: the module refused or failed the query, or the
/// connection dropped (which reconnects).
enum Stop {
    Failed(ApiError),
    Disconnected,
}

/// Read one watch stream, calling `on_value` on each snapshot.
async fn stream<T: DeserializeOwned>(
    method: &str,
    args: &Value,
    signal: &AbortSignal,
    on_value: &impl Fn(T),
) -> Stop {
    let Ok(response) = send("watch", method, args, stored_token(), Some(signal), false).await
    else {
        return Stop::Disconnected;
    };
    if !response.ok() {
        if matches!(response.status(), 502..=504) {
            return Stop::Disconnected;
        }
        return match text(&response).await.map(|body| decode::<Value>(&body)) {
            Ok(Err(failure)) => Stop::Failed(failure),
            _ => Stop::Disconnected,
        };
    }
    let Some(reader) = response.body().map(|body| {
        body.get_reader()
            .unchecked_into::<ReadableStreamDefaultReader>()
    }) else {
        return Stop::Disconnected;
    };
    let mut buffer = String::new();
    loop {
        let Ok(chunk) = JsFuture::from(reader.read()).await else {
            return Stop::Disconnected;
        };
        if js_sys::Reflect::get(&chunk, &"done".into())
            .ok()
            .and_then(|done| done.as_bool())
            .unwrap_or(true)
        {
            return Stop::Disconnected;
        }
        let Ok(bytes) = js_sys::Reflect::get(&chunk, &"value".into()) else {
            return Stop::Disconnected;
        };
        buffer.push_str(&String::from_utf8_lossy(
            &js_sys::Uint8Array::new(&bytes).to_vec(),
        ));
        // Server-sent events end with a blank line.
        while let Some(end) = buffer.find("\n\n") {
            let event: String = buffer.drain(..end + 2).collect();
            let (mut kind, mut data) = ("", String::new());
            for line in event.lines() {
                if let Some(value) = line.strip_prefix("event:") {
                    kind = value.trim();
                } else if let Some(value) = line.strip_prefix("data:") {
                    data.push_str(value.trim_start());
                }
            }
            match kind {
                "snapshot" => match serde_json::from_str::<Snapshot<T>>(&data) {
                    Ok(snapshot) => on_value(snapshot.value),
                    Err(error) => return Stop::Failed(ApiError::new("DECODE", &error.to_string())),
                },
                "error" => {
                    let failure: ApiError =
                        serde_json::from_str(&data).unwrap_or_else(|_| ApiError::unavailable());
                    if failure.code == "shutdown" {
                        return Stop::Disconnected;
                    }
                    return Stop::Failed(failure);
                }
                _ => {}
            }
        }
    }
}

/// Watch a query until the returned handle drops. Dropped connections
/// reconnect; a failure the module reports ends the watch with `on_error`.
/// `on_connected` hears when snapshots start arriving (`true`) and when the
/// stream stops (`false`).
pub fn watch<T: DeserializeOwned + 'static>(
    method: &'static str,
    args: Value,
    on_value: impl Fn(T) + 'static,
    on_error: impl Fn(ApiError) + 'static,
    on_connected: impl Fn(bool) + 'static,
) -> Watch {
    let controller = AbortController::new().expect("AbortController is available");
    let signal = controller.signal();
    let token = stored_token();
    spawn_local(async move {
        let connected = std::cell::Cell::new(false);
        let set_connected = |now: bool| {
            if connected.replace(now) != now {
                on_connected(now);
            }
        };
        loop {
            let on_snapshot = |value: T| {
                set_connected(true);
                on_value(value);
            };
            let stop = stream(method, &args, &signal, &on_snapshot).await;
            // A sign-out for the old token must not clear its replacement.
            if signal.aborted() || token != stored_token() {
                return;
            }
            set_connected(false);
            match stop {
                Stop::Failed(failure) => return on_error(failure),
                Stop::Disconnected => sleep(RECONNECT_MS).await,
            }
        }
    });
    Watch(controller)
}

/// Keep a watch running while the calling component lives, restarting it
/// whenever `args` changes (it should read every signal the query depends on,
/// such as the session token). `None` pauses it.
pub fn follow<T: DeserializeOwned + 'static>(
    method: &'static str,
    args: impl Fn() -> Option<Value> + 'static,
    on_value: impl Fn(T) + Clone + 'static,
    on_error: impl Fn(ApiError) + Clone + 'static,
) {
    follow_connected(method, args, on_value, on_error, |_| {});
}

/// Like [`follow`], also reporting whether the watch is connected; a paused
/// watch counts as disconnected.
pub fn follow_connected<T: DeserializeOwned + 'static>(
    method: &'static str,
    args: impl Fn() -> Option<Value> + 'static,
    on_value: impl Fn(T) + Clone + 'static,
    on_error: impl Fn(ApiError) + Clone + 'static,
    on_connected: impl Fn(bool) + Clone + 'static,
) {
    let current = StoredValue::new_local(None::<Watch>);
    Effect::new(move |_| {
        let next = args().map(|args| {
            watch(
                method,
                args,
                on_value.clone(),
                on_error.clone(),
                on_connected.clone(),
            )
        });
        if next.is_none() {
            on_connected(false);
        }
        current.set_value(next);
    });
    on_cleanup(move || current.set_value(None));
}
