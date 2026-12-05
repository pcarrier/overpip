//! Local games share one device. Each seat in a duel can be played by a bot.
//! Browser storage keeps the game and bot preferences across reloads.

use std::time::Duration;

use leptos::prelude::*;
use overpip_core::api::{MatchView, NICKNAME_MAX, Player, Status, Summary, Table};
use overpip_core::bot::{Difficulty, duel_move};
use overpip_core::rules::{Game, PLAYER_COUNTS, RecordedMove};
use serde::{Deserialize, Serialize};

use crate::board::Board;
use crate::bot_controls::{BotControls, BotSettings};
use crate::i18n::{t, tf};

const BOTS_KEY: &str = "overpip.bots";
const STORAGE_KEY: &str = "overpip.local";

#[derive(Clone, Serialize, Deserialize)]
struct LocalGame {
    names: Vec<String>,
    game: Game,
    moves: Vec<RecordedMove>,
}

impl LocalGame {
    fn new(names: Vec<String>) -> Self {
        Self {
            game: Game::new(names.len(), &mut random),
            names,
            moves: Vec::new(),
        }
    }

    fn bot_turn(&self, settings: BotSettings) -> bool {
        self.game.players() == 2
            && self.game.winner.is_none()
            && settings.enabled[usize::from(self.game.turn)]
    }

    fn bot_move(&self, difficulty: Difficulty) -> Option<usize> {
        let game = &self.game;
        let off_board = game
            .covered
            .iter()
            .copied()
            .chain(game.rounds.iter().filter_map(|r| r.trophy));
        duel_move(
            &game.board,
            game.next_card()?,
            off_board,
            difficulty,
            &mut random,
        )
    }

    fn play(&mut self, index: usize) {
        let Some(card) = self.game.next_card() else {
            return;
        };
        let (player, round) = (self.game.turn, self.game.rounds.len() as u16);
        if self.game.play(index, &mut random).is_ok() {
            self.moves.push(RecordedMove {
                player,
                index: index as u16,
                card,
                round,
            });
            save(Some(self));
        }
    }

    fn view(&self, bots: BotSettings) -> MatchView {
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
                next_card: self
                    .game
                    .next_card()
                    .filter(|_| !finished && !self.bot_turn(bots)),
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
    let settings = RwSignal::new(
        storage()
            .and_then(|store| store.get_item(BOTS_KEY).ok()?)
            .and_then(|saved| serde_json::from_str::<BotSettings>(&saved).ok())
            .unwrap_or_default(),
    );
    Effect::new(move |_| {
        let prefs = settings.get();
        if let Some(store) = storage() {
            _ = store.set_item(BOTS_KEY, &serde_json::to_string(&prefs).unwrap());
        }
    });

    let started = move || current.with(Option::is_some);
    let bot_turn =
        move || current.with(|local| local.as_ref().is_some_and(|g| g.bot_turn(settings.get())));
    let duel = move || current.with(|g| g.as_ref().is_some_and(|g| g.game.players() == 2));
    let seat_names = Signal::derive(move || {
        current.with(|game| {
            std::array::from_fn(|seat| {
                game.as_ref()
                    .map(|g| g.names[seat].clone())
                    .unwrap_or_else(|| default_name(seat))
            })
        })
    });
    let play = Callback::new(move |index: u16| {
        current.update(|local| {
            if let Some(local) = local
                && !local.bot_turn(settings.get_untracked())
            {
                local.play(usize::from(index));
            }
        });
    });

    // Re-arm on load, on each move (even if the round winner plays again),
    // or when a control changes. Leaving the page cancels the pending turn.
    Effect::new(move |_| {
        let prefs = settings.get();
        let pending = current.with(|local| {
            local.as_ref().is_some_and(|g| {
                g.game.players() == 2
                    && (g.bot_turn(prefs)
                        || (g.game.winner.is_some()
                            && prefs.auto_restart
                            && prefs.enabled.contains(&true)))
            })
        });
        if !pending {
            return;
        }
        let advance = move || {
            current.update(|local| {
                let Some(local) = local else { return };
                if local.bot_turn(prefs) {
                    if let Some(index) =
                        local.bot_move(prefs.difficulty[usize::from(local.game.turn)])
                    {
                        local.play(index);
                    }
                } else if local.game.winner.is_some() {
                    *local = LocalGame::new(local.names.clone());
                    save(Some(local));
                }
            })
        };
        if let Ok(timer) =
            set_timeout_with_handle(advance, Duration::from_millis(prefs.delay_ms.into()))
        {
            on_cleanup(move || timer.clear());
        }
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
            <Show when=started fallback=move || view! { <Setup current=current settings=settings /> }>
                <Board
                    game=Signal::derive(move || {
                        current.with(|local| local.as_ref().expect("shown once started").view(settings.get()))
                    })
                    me=Signal::derive(|| None)
                    busy=Signal::derive(bot_turn)
                    on_play=play
                    extra=ViewFn::from(move || view! {
                        <Show when=duel>
                            <BotControls settings=settings names=seat_names />
                        </Show>
                    })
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

fn seat_name(names: RwSignal<Vec<String>>, seat: usize) -> String {
    let name: String = names.with(|names| names[seat].trim().chars().take(NICKNAME_MAX).collect());
    if name.is_empty() {
        default_name(seat)
    } else {
        name
    }
}

/// Choose the players for a new game on this device.
#[component]
fn Setup(current: RwSignal<Option<LocalGame>>, settings: RwSignal<BotSettings>) -> impl IntoView {
    let capacity = RwSignal::new(2usize);
    let names = RwSignal::new((0..4).map(|_| String::new()).collect::<Vec<_>>());
    let start = move |event: leptos::ev::SubmitEvent| {
        event.prevent_default();
        let count = capacity.get_untracked();
        let local = LocalGame::new((0..count).map(|seat| seat_name(names, seat)).collect());
        save(Some(&local));
        current.set(Some(local));
    };

    view! {
        <form class="panel local-setup" on:submit=start>
            <h1>{move || t("local.setupTitle")}</h1>
            <p>{move || t(if capacity.get() == 2 { "local.duelText" } else { "local.setupText" })}</p>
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
            <Show when=move || capacity.get() == 2>
                <BotControls settings=settings names=Signal::derive(move || std::array::from_fn(|seat| seat_name(names, seat))) />
            </Show>
            <button class="primary" type="submit"><crate::Icon name="play" />{move || t("local.start")}</button>
        </form>
    }
}
