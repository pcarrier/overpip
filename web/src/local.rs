//! Games played on one device, passed from player to player. The browser runs
//! the shared rules itself, so no server is involved, and keeps the game in
//! local storage so a reload picks up where it left off.

use leptos::prelude::*;
use overpip_core::api::{MatchView, NICKNAME_MAX, Player, Status, Summary, Table};
use overpip_core::rules::{Game, PLAYER_COUNTS, RecordedMove};
use serde::{Deserialize, Serialize};

use crate::board::Board;
use crate::i18n::{t, tf};

const STORAGE_KEY: &str = "overpip.local";

#[derive(Clone, Serialize, Deserialize)]
struct LocalGame {
    names: Vec<String>,
    game: Game,
    moves: Vec<RecordedMove>,
}

impl LocalGame {
    fn view(&self) -> MatchView {
        let finished = self.game.winner.is_some();
        let players = self
            .names
            .iter()
            .enumerate()
            .map(|(seat, name)| Player {
                id: format!("local-{seat}"),
                name: name.clone(),
            })
            .collect();
        MatchView {
            summary: Summary {
                id: String::from("local"),
                capacity: self.names.len() as u8,
                players,
                status: if finished {
                    Status::Finished
                } else {
                    Status::Playing
                },
                winner: self.game.winner,
            },
            table: Some(Table {
                board: self.game.board.clone(),
                turn: self.game.turn,
                rounds: self.game.rounds.clone(),
                deck_sizes: self
                    .game
                    .decks
                    .iter()
                    .map(|deck| deck.len() as u16)
                    .collect(),
                next_card: self.game.next_card().filter(|_| !finished),
                moves: if finished {
                    self.moves.clone()
                } else {
                    Vec::new()
                },
            }),
        }
    }
}

/// Uniform in `0..n`; shuffles here need no protection from the players.
fn random(n: usize) -> usize {
    ((js_sys::Math::random() * n as f64) as usize).min(n - 1)
}

fn storage() -> Option<web_sys::Storage> {
    web_sys::window()?.local_storage().ok()?
}

fn load() -> Option<LocalGame> {
    let saved = storage()?.get_item(STORAGE_KEY).ok()??;
    serde_json::from_str(&saved).ok()
}

pub fn has_saved_game() -> bool {
    load().is_some()
}

fn save(game: Option<&LocalGame>) {
    let Some(storage) = storage() else { return };
    _ = match game.and_then(|game| serde_json::to_string(game).ok()) {
        Some(json) => storage.set_item(STORAGE_KEY, &json),
        None => storage.remove_item(STORAGE_KEY),
    };
}

fn default_name(seat: usize) -> String {
    tf("local.player", &[("n", &(seat + 1))])
}

#[component]
pub fn LocalPage() -> impl IntoView {
    let current = RwSignal::new(load());
    let started = move || current.with(Option::is_some);
    let play = Callback::new(move |index: u16| {
        current.update(|local| {
            let Some(local) = local else { return };
            let game = &mut local.game;
            let Some(card) = game.next_card() else { return };
            let (player, round) = (game.turn, game.rounds.len() as u16);
            if game.play(usize::from(index), &mut random).is_ok() {
                local.moves.push(RecordedMove {
                    player,
                    index,
                    card,
                    round,
                });
            }
        });
        current.with_untracked(|local| save(local.as_ref()));
    });
    let quit = move |_| {
        let finished = current.with_untracked(|local| {
            local
                .as_ref()
                .is_some_and(|local| local.game.winner.is_some())
        });
        let confirmed = finished
            || web_sys::window()
                .and_then(|window| window.confirm_with_message(&t("local.confirmAbandon")).ok())
                .unwrap_or(true);
        if confirmed {
            save(None);
            current.set(None);
        }
    };

    view! {
        <section class="match">
            <Show when=started fallback=move || view! { <Setup current=current /> }>
                <Board
                    game=Signal::derive(move || {
                        current.with(|local| local.as_ref().expect("shown once started").view())
                    })
                    me=Signal::derive(|| None)
                    busy=Signal::derive(|| false)
                    on_play=play
                    local=true
                />
                <div class="local-actions">
                    <button class="quiet" on:click=quit>
                        {move || if current.with(|local| local.as_ref().is_some_and(|local| local.game.winner.is_some())) {
                            view! { <crate::Icon name="rotate" />{t("local.newGame")} }
                        } else {
                            view! { <crate::Icon name="xmark" />{t("local.abandon")} }
                        }}
                    </button>
                </div>
            </Show>
        </section>
    }
}

/// Choose the players for a new game on this device.
#[component]
fn Setup(current: RwSignal<Option<LocalGame>>) -> impl IntoView {
    let capacity = RwSignal::new(2usize);
    let names = RwSignal::new((0..4).map(|_| String::new()).collect::<Vec<_>>());
    let start = move |event: leptos::ev::SubmitEvent| {
        event.prevent_default();
        let count = capacity.get_untracked();
        let names = names.with_untracked(|names| {
            names[..count]
                .iter()
                .enumerate()
                .map(|(seat, name)| {
                    let name: String = name.trim().chars().take(NICKNAME_MAX).collect();
                    if name.is_empty() {
                        default_name(seat)
                    } else {
                        name
                    }
                })
                .collect()
        });
        let local = LocalGame {
            names,
            game: Game::new(count, &mut random),
            moves: Vec::new(),
        };
        save(Some(&local));
        current.set(Some(local));
    };

    view! {
        <form class="panel local-setup" on:submit=start>
            <h1>{move || t("local.setupTitle")}</h1>
            <p>{move || t("local.setupText")}</p>
            <div class="segments" role="group" aria-label=move || t("lobby.playerCount")>
                {PLAYER_COUNTS.map(|count| {
                    let count = usize::from(count);
                    view! {
                        <button
                            type="button"
                            aria-pressed=move || if capacity.get() == count { "true" } else { "false" }
                            on:click=move |_| capacity.set(count)
                        >
                            {count}<span>{move || t("lobby.players")}</span>
                        </button>
                    }
                }).into_iter().collect_view()}
            </div>
            <div class="local-names">
                {(0..4).map(|seat| view! {
                    <Show when=move || seat < capacity.get()>
                        <label>
                            {move || default_name(seat)}
                            <input
                                type="text"
                                maxlength=NICKNAME_MAX.to_string()
                                placeholder=move || default_name(seat)
                                prop:value=move || names.with(|names| names[seat].clone())
                                on:input=move |event| {
                                    let value = event_target_value(&event);
                                    names.update(|names| names[seat] = value);
                                }
                            />
                        </label>
                    </Show>
                }).collect_view()}
            </div>
            <button class="primary" type="submit"><crate::Icon name="play" />{move || t("local.start")}</button>
        </form>
    }
}
