//! Per-seat controls for a local duel.

use leptos::prelude::*;
use overpip_core::bot::Difficulty;
use serde::{Deserialize, Serialize};

use crate::Icon;
use crate::i18n::{t, tf};

#[derive(Clone, Copy, Default, Serialize, Deserialize)]
pub struct BotSettings {
    pub enabled: [bool; 2],
    pub difficulty: [Difficulty; 2],
    pub delay_ms: u32,
    pub auto_restart: bool,
}

const LEVELS: [(Difficulty, &str); 5] = [
    (Difficulty::Beginner, "beginner"),
    (Difficulty::Easy, "easy"),
    (Difficulty::Medium, "medium"),
    (Difficulty::Hard, "hard"),
    (Difficulty::Expert, "expert"),
];

#[component]
pub fn BotControls(settings: RwSignal<BotSettings>, names: Signal<[String; 2]>) -> impl IntoView {
    view! {
        <div class="bot-controls">
            {[0, 1].map(|seat| {
                let name = move || names.with(|names| names[seat].clone());
                let toggle = move || tf("bot.forPlayer", &[("name", &name())]);
                view! {
                    <div class="bot-group">
                        <button type="button" title=toggle aria-label=toggle
                            aria-pressed=move || settings.with(|s| s.enabled[seat].to_string())
                            on:click=move |_| settings.update(|s| s.enabled[seat] = !s.enabled[seat])>
                            <Icon name="robot" />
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
            })}
            <Show when=move || settings.with(|s| s.enabled.contains(&true))>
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
