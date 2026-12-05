//! Per-seat controls for a local game.

use leptos::prelude::*;
use overpip_core::bot::Difficulty;
use serde::{Deserialize, Deserializer, Serialize};

use crate::Icon;
use crate::i18n::{t, tf};

#[derive(Clone, Copy, Default, Serialize, Deserialize)]
pub struct BotSettings {
    #[serde(deserialize_with = "read_seats")]
    pub enabled: [bool; 4],
    #[serde(deserialize_with = "read_seats")]
    pub difficulty: [Difficulty; 4],
    pub delay_ms: u32,
    pub auto_restart: bool,
}

// Older saves contain two entries. Keep both seats and default the added seats.
fn read_seats<'de, D, T>(deserializer: D) -> Result<[T; 4], D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de> + Default,
{
    let saved = Vec::<T>::deserialize(deserializer)?;
    let mut seats = [(); 4].map(|_| T::default());
    for (seat, value) in seats.iter_mut().zip(saved) {
        *seat = value;
    }
    Ok(seats)
}

impl BotSettings {
    pub fn any_enabled(&self, players: usize) -> bool {
        self.enabled[..players].contains(&true)
    }
}

// Font Awesome Free 6.7.2, CC BY 4.0 (see assets/action-icons.svg).
// Embed the glyph so a pressed button never depends on a cached external sprite.
const ROBOT: &str = "M320 0c17.7 0 32 14.3 32 32l0 64 120 0c39.8 0 72 32.2 72 72l0 272c0 39.8-32.2 72-72 72l-304 0c-39.8 0-72-32.2-72-72l0-272c0-39.8 32.2-72 72-72l120 0 0-64c0-17.7 14.3-32 32-32zM208 384c-8.8 0-16 7.2-16 16s7.2 16 16 16l32 0c8.8 0 16-7.2 16-16s-7.2-16-16-16l-32 0zm96 0c-8.8 0-16 7.2-16 16s7.2 16 16 16l32 0c8.8 0 16-7.2 16-16s-7.2-16-16-16l-32 0zm96 0c-8.8 0-16 7.2-16 16s7.2 16 16 16l32 0c8.8 0 16-7.2 16-16s-7.2-16-16-16l-32 0zM264 256a40 40 0 1 0 -80 0 40 40 0 1 0 80 0zm152 40a40 40 0 1 0 0-80 40 40 0 1 0 0 80zM48 224l16 0 0 192-16 0c-26.5 0-48-21.5-48-48l0-96c0-26.5 21.5-48 48-48zm544 0c26.5 0 48 21.5 48 48l0 96c0 26.5-21.5 48-48 48l-16 0 0-192 16 0z";

const LEVELS: [(Difficulty, &str); 5] = [
    (Difficulty::Beginner, "beginner"),
    (Difficulty::Easy, "easy"),
    (Difficulty::Medium, "medium"),
    (Difficulty::Hard, "hard"),
    (Difficulty::Expert, "expert"),
];

#[component]
pub fn BotControls(settings: RwSignal<BotSettings>, names: Signal<Vec<String>>) -> impl IntoView {
    view! {
        <div class="bot-controls" class:multiplayer=move || names.with(|names| names.len() > 2)>
            <For each=move || 0..names.with(Vec::len) key=|seat| *seat let:seat>
                {
                    let name = move || names.with(|names| names.get(seat).cloned().unwrap_or_default());
                    let toggle = move || tf("bot.forPlayer", &[("name", &name())]);
                    view! {
                        <div class="bot-group">
                            <button type="button" title=toggle aria-label=toggle
                                aria-pressed=move || settings.with(|s| s.enabled[seat].to_string())
                                on:click=move |_| settings.update(|s| s.enabled[seat] = !s.enabled[seat])>
                                <svg class="action-icon" viewBox="0 0 640 512" aria-hidden="true" focusable="false"><path fill="currentColor" d=ROBOT /></svg>
                            </button>
                            <select aria-label=move || format!("{} · {}", name(), t("bot.difficulty"))
                                on:change=move |ev| {
                                    let key = event_target_value(&ev);
                                    if let Some(&(level, _)) = LEVELS.iter().find(|(_, id)| *id == key) {
                                        settings.update(|s| s.difficulty[seat] = level);
                                    }
                                }>
                                {LEVELS.map(|(level, key)| view! {
                                    <option value=key selected=move || settings.with(|s| s.difficulty[seat] == level)>
                                        {move || t(&format!("bot.{key}"))}
                                    </option>
                                })}
                            </select>
                        </div>
                    }
                }
            </For>
            <Show when=move || settings.with(|s| s.any_enabled(names.with(Vec::len)))>
                <label class="bot-delay">{move || t("bot.delay")}
                    <input type="number" min="0" max="10000" step="100"
                        prop:value=move || settings.with(|s| s.delay_ms.to_string())
                        on:input=move |ev| {
                            let ms = event_target_value(&ev).parse::<i64>().unwrap_or(0).clamp(0, 10000);
                            settings.update(|s| s.delay_ms = ms as u32);
                        } />
                </label>
                <button type="button"
                    aria-pressed=move || settings.with(|s| s.auto_restart.to_string())
                    on:click=move |_| settings.update(|s| s.auto_restart = !s.auto_restart)>
                    <Icon name="rotate" />" "{move || t("bot.autoRestart")}
                </button>
            </Show>
        </div>
    }
}
