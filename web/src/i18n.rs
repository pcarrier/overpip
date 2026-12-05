//! Interface text in several languages. The language comes from the menu,
//! remembered in local storage, or else the browser's preferences; any
//! string a translation lacks falls back to English.

use std::collections::HashMap;
use std::sync::LazyLock;

use leptos::prelude::*;
use overpip_core::api::NICKNAME_MAX;
use overpip_core::rules::Card;
use serde_json::Value;

use crate::api::ApiError;

/// Language codes, in menu order.
pub const LANGUAGES: [&str; 12] = [
    "bg", "de", "en", "eo", "es", "fr", "it", "ja", "ko", "pt", "ru", "zh",
];

const SOURCES: [(&str, &str); 12] = [
    ("bg", include_str!("../locales/bg.json")),
    ("de", include_str!("../locales/de.json")),
    ("en", include_str!("../locales/en.json")),
    ("eo", include_str!("../locales/eo.json")),
    ("es", include_str!("../locales/es.json")),
    ("fr", include_str!("../locales/fr.json")),
    ("it", include_str!("../locales/it.json")),
    ("ja", include_str!("../locales/ja.json")),
    ("ko", include_str!("../locales/ko.json")),
    ("pt", include_str!("../locales/pt.json")),
    ("ru", include_str!("../locales/ru.json")),
    ("zh", include_str!("../locales/zh.json")),
];

const STORAGE_KEY: &str = "overpip.lang";

/// Every language's strings, flattened to dotted keys.
static TABLES: LazyLock<HashMap<&'static str, HashMap<String, String>>> = LazyLock::new(|| {
    SOURCES
        .iter()
        .map(|(code, source)| {
            let mut table = HashMap::new();
            let value: Value = serde_json::from_str(source).expect("translations are JSON");
            flatten("", &value, &mut table);
            (*code, table)
        })
        .collect()
});

fn flatten(prefix: &str, value: &Value, table: &mut HashMap<String, String>) {
    match value {
        Value::Object(fields) => {
            for (key, value) in fields {
                let key = if prefix.is_empty() {
                    key.clone()
                } else {
                    format!("{prefix}.{key}")
                };
                flatten(&key, value, table);
            }
        }
        Value::String(text) => {
            table.insert(String::from(prefix), text.clone());
        }
        _ => {}
    }
}

fn storage() -> Option<web_sys::Storage> {
    web_sys::window()?.local_storage().ok()?
}

fn supported(code: &str) -> Option<&'static str> {
    let base = code.split(['-', '_']).next()?.to_ascii_lowercase();
    LANGUAGES.into_iter().find(|language| *language == base)
}

/// The remembered choice, else the first supported browser preference.
fn initial() -> &'static str {
    let remembered = storage()
        .and_then(|storage| storage.get_item(STORAGE_KEY).ok().flatten())
        .and_then(|code| supported(&code));
    remembered
        .or_else(|| {
            let languages = web_sys::window()?.navigator().languages();
            languages
                .iter()
                .filter_map(|language| language.as_string())
                .find_map(|language| supported(&language))
        })
        .unwrap_or("en")
}

thread_local! {
    static LANG: ArcRwSignal<&'static str> = ArcRwSignal::new(initial());
}

/// The current language; reading it tracks changes.
pub fn lang() -> &'static str {
    LANG.with(|lang| lang.get())
}

pub fn set_lang(code: &str) {
    let Some(code) = supported(code) else { return };
    if let Some(storage) = storage() {
        _ = storage.set_item(STORAGE_KEY, code);
    }
    LANG.with(|lang| lang.set(code));
}

/// Keep `<html lang>` in step, so screen readers and CJK glyphs follow.
pub fn follow_document_language() {
    Effect::new(move |_| {
        let code = lang();
        let tag = if code == "zh" { "zh-Hans" } else { code };
        if let Some(root) = web_sys::window()
            .and_then(|window| window.document())
            .and_then(|document| document.document_element())
        {
            _ = root.set_attribute("lang", tag);
        }
    });
}

fn lookup(code: &str, key: &str) -> Option<String> {
    TABLES.get(code)?.get(key).cloned()
}

/// The text for `key` in the current language.
pub fn t(key: &str) -> String {
    lookup(lang(), key)
        .or_else(|| lookup("en", key))
        .unwrap_or_else(|| String::from(key))
}

/// The text for `key` with each `{name}` replaced.
pub fn tf(key: &str, fields: &[(&str, &dyn std::fmt::Display)]) -> String {
    fields.iter().fold(t(key), |text, (name, value)| {
        text.replace(&format!("{{{name}}}"), &value.to_string())
    })
}

pub fn color_name(color: u8) -> String {
    t(&format!("colors.{color}"))
}

pub fn card_name(card: Card) -> String {
    tf(
        "card",
        &[("color", &color_name(card.color)), ("rank", &card.rank)],
    )
}

/// A failure in the current language, by its code; the server's own message
/// for anything unknown.
pub fn error(failure: &ApiError) -> String {
    let code = match (failure.code.as_str(), failure.message.as_str()) {
        ("ILLEGAL_MOVE", "The game is over.") => "FINISHED",
        ("ILLEGAL_MOVE", "You have no card to play.") => "NO_CARD",
        ("ILLEGAL_MOVE", _) => "SQUARE",
        ("NOT_FOUND", message) if message != "Game not found." => return failure.message.clone(),
        (code, _) => code,
    };
    let key = format!("errors.{code}");
    if lookup("en", &key).is_none() {
        return failure.message.clone();
    }
    tf(&key, &[("max", &NICKNAME_MAX)])
}

/// The language menu.
#[component]
pub fn LanguageMenu() -> impl IntoView {
    view! {
        <select
            class="quiet language"
            aria-label=move || t("nav.language")
            on:change=move |event| set_lang(&event_target_value(&event))
        >
            {LANGUAGES.map(|code| view! {
                <option value=code selected=move || lang() == code>{code.to_uppercase()}</option>
            }).into_iter().collect_view()}
        </select>
    }
}
