//! Passkey ceremonies in the browser, through the WebAuthn JSON helpers:
//! `PublicKeyCredential.parse…OptionsFromJSON`, `navigator.credentials` and
//! `PublicKeyCredential.toJSON()`.

use js_sys::{Function, JSON, Object, Reflect};
use serde::Deserialize;
use serde_json::Value;
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::JsFuture;

use crate::api::ApiError;

/// What a module's `*_start` method answers.
#[derive(Deserialize)]
pub struct Ceremony {
    pub flow: String,
    pub options: Value,
}

/// The credential a ceremony produced: its ID and its `toJSON()` text.
pub struct Response {
    pub id: String,
    pub json: String,
}

fn unsupported() -> ApiError {
    ApiError::new(
        "PASSKEYS_UNSUPPORTED",
        "This browser does not support passkeys.",
    )
}

fn get(target: &JsValue, name: &str) -> Result<JsValue, ApiError> {
    Reflect::get(target, &name.into()).map_err(|_| unsupported())
}

fn method(target: &JsValue, name: &str) -> Result<Function, ApiError> {
    get(target, name)?.dyn_into().map_err(|_| unsupported())
}

/// Run `navigator.credentials.{create|get}` with options in their JSON form.
async fn ceremony(parse: &str, action: &str, options: &Value) -> Result<Response, ApiError> {
    let window: JsValue = web_sys::window().ok_or_else(unsupported)?.into();
    let class = get(&window, "PublicKeyCredential")?;
    let json = JSON::parse(&options.to_string()).map_err(|_| unsupported())?;
    let public_key = method(&class, parse)?
        .call1(&class, &json)
        .map_err(|_| unsupported())?;
    let request = Object::new();
    Reflect::set(&request, &"publicKey".into(), &public_key).map_err(|_| unsupported())?;
    let credentials = get(&get(&window, "navigator")?, "credentials")?;
    let promise = method(&credentials, action)?
        .call1(&credentials, &request)
        .map_err(|_| unsupported())?;
    let credential = JsFuture::from(js_sys::Promise::from(promise))
        .await
        .map_err(|_| ApiError::new("PASSKEY_CANCELLED", "The passkey request was cancelled."))?;
    let id = get(&credential, "id")?
        .as_string()
        .ok_or_else(unsupported)?;
    let encoded = method(&credential, "toJSON")?
        .call0(&credential)
        .map_err(|_| unsupported())?;
    let json = JSON::stringify(&encoded).map_err(|_| unsupported())?.into();
    Ok(Response { id, json })
}

pub async fn create(options: &Value) -> Result<Response, ApiError> {
    ceremony("parseCreationOptionsFromJSON", "create", options).await
}

pub async fn sign_in(options: &Value) -> Result<Response, ApiError> {
    ceremony("parseRequestOptionsFromJSON", "get", options).await
}
