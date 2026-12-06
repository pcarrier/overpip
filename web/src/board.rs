//! A game in progress or finished: the table, the revealed card, the players,
//! and move-by-move replay of finished games.

use std::collections::BTreeSet;

use leptos::prelude::*;
use overpip_core::api::{MatchView, Player, Present, Status, Table};
use overpip_core::rules::{
    LIMIT, ROUNDS_TO_WIN, Reason, Round, SIZE, board_after, colors_of, line_length, round_wins,
    targets, visible_area,
};

use crate::cards::{Face, Marker};
use crate::i18n::{card_name, color_name, t, tf};

fn describe_round(round: &Round, index: usize, players: &[Player]) -> String {
    let number = index + 1;
    let Some(winner) = round.winner.map(usize::from) else {
        return tf("round.tie", &[("round", &number)]);
    };
    let name = &players[winner].name;
    let outcome = match round.reason {
        Reason::Line => tf("round.line", &[("round", &number), ("name", name)]),
        Reason::Blocked => {
            let score = round.scores[winner];
            tf(
                "round.blocked",
                &[
                    ("round", &number),
                    ("name", name),
                    ("lines", &score.lines),
                    ("points", &score.points),
                ],
            )
        }
    };
    match round.trophy {
        Some(card) => {
            let kept = tf("round.kept", &[("name", name), ("card", &card_name(card))]);
            format!("{outcome} {kept}")
        }
        None => outcome,
    }
}

/// A square's name, like `F6`.
fn position(index: usize) -> String {
    format!(
        "{}{}",
        char::from(b'A' + (index % SIZE) as u8),
        index / SIZE + 1
    )
}

#[component]
pub fn Board(
    game: Signal<MatchView>,
    /// The viewer's account ID.
    me: Signal<Option<String>>,
    busy: Signal<bool>,
    on_play: Callback<u16>,
    /// Every seat plays on this device: whoever's turn it is may move.
    #[prop(optional)]
    local: bool,
    /// Who is on the page, to mark seated players who are.
    #[prop(optional)]
    present: Option<Signal<Vec<Present>>>,
    /// Shown under the players.
    #[prop(optional)]
    extra: Option<ViewFn>,
) -> impl IntoView {
    let table =
        Memo::new(move |_| game.with(|game| game.table.clone().unwrap_or_else(empty_table)));
    let players = Memo::new(move |_| game.with(|game| game.summary.players.clone()));
    let status = Memo::new(move |_| game.with(|game| game.summary.status));
    let count = move || players.with(Vec::len);

    // Replay: finished games carry every move; `step` counts how many are shown.
    let replay = RwSignal::new(None::<usize>);
    let total = move || table.with(|table| table.moves.len());
    let step = move || replay.get().unwrap_or_else(total).min(total());
    Effect::new(move |_| {
        if status.get() == Status::Playing {
            replay.set(None);
        }
    });
    let live = move || step() == total();
    let shown_round = move || {
        table.with(|table| {
            step()
                .checked_sub(1)
                .map_or(0, |last| table.moves[last].round)
        })
    };
    let board = Memo::new(move |_| {
        if live() {
            table.with(|table| table.board.clone())
        } else {
            table.with(|table| board_after(&table.moves, step()))
        }
    });
    let round_ended = move || {
        step() > 0
            && if live() {
                status.get() == Status::Finished
            } else {
                table.with(|table| table.moves[step()].round != shown_round())
            }
    };
    let winning = move |index: usize| {
        round_ended()
            && table.with(|table| {
                table
                    .rounds
                    .get(usize::from(shown_round()))
                    .is_some_and(|round| round.line.contains(&(index as u16)))
            })
    };

    let seat = move || {
        me.with(|me| {
            players.with(|players| {
                players
                    .iter()
                    .position(|player| Some(&player.id) == me.as_ref())
            })
        })
    };
    let turn = move || table.with(|table| usize::from(table.turn));
    let active = move || {
        status.get() == Status::Playing
            && (if local {
                !busy.get()
            } else {
                seat() == Some(turn())
            })
    };
    let next_card = move || table.with(|table| table.next_card);
    let open = Memo::new(move |_| match next_card() {
        Some(card) if active() => board
            .with(|board| targets(board, card.rank))
            .into_iter()
            .collect(),
        _ => BTreeSet::new(),
    });
    let playable = move |index: usize| !busy.get() && open.with(|open| open.contains(&index));

    let area = Memo::new(move |_| {
        board.with(|board| visible_area(board, status.get() == Status::Playing))
    });
    let squares = move || area.get().cells().collect::<Vec<usize>>();
    let style = move || {
        let area = area.get();
        let columns = area.width();
        // The extra ring of legal moves can make the visible area taller than LIMIT.
        let span = LIMIT.max(columns).max(area.height());
        format!(
            "--size: {columns}; --span: {span}; width: {}%",
            (100 * columns / LIMIT).min(100)
        )
    };
    let heading = move || {
        let rounds = table.with(|table| table.rounds.len());
        players.with(|players| match game.with(|game| game.summary.winner) {
            Some(winner) => tf(
                "board.wins",
                &[("name", &players[usize::from(winner)].name)],
            ),
            None if active() && !local => tf("board.yourTurn", &[("round", &(rounds + 1))]),
            None => tf(
                "board.toPlay",
                &[("round", &(rounds + 1)), ("name", &players[turn()].name)],
            ),
        })
    };

    view! {
        <div class="table">
            <section class="board-wrap" aria-label=move || t("board.label")>
                <div class="board" style=style>
                    <For each=squares key=|index| *index let:index>
                        {
                            // Only this square's card: the face remounts, and animates in, when it changes.
                            let card = Memo::new(move |_| board.with(|board| board[index]));
                            let label = move || {
                                let card = card.get().map_or_else(|| t("board.empty"), card_name);
                                format!("{}, {card}", position(index))
                            };
                            view! {
                                <button
                                    class="cell"
                                    class:target=move || playable(index)
                                    class:winner=move || winning(index)
                                    aria-label=label
                                    aria-disabled=move || if playable(index) { "false" } else { "true" }
                                    on:click=move |_| {
                                        if playable(index) {
                                            on_play.run(index as u16);
                                        }
                                    }
                                >
                                    {move || card.get().map(|card| view! { <Face card=card /> })}
                                </button>
                            }
                        }
                    </For>
                </div>
                <Show when=move || status.get() == Status::Finished>
                    <div class="replay">
                        <button class="quiet" disabled=move || step() == 0 on:click=move |_| replay.set(Some(step() - 1))>
                            <crate::Icon name="backward-step" />{move || t("board.previous")}
                        </button>
                        <label>
                            {move || tf("board.replayStatus", &[("round", &(shown_round() + 1)), ("step", &step()), ("total", &total())]) + " "}
                            <input
                                aria-label=move || t("board.replayMove")
                                type="range"
                                min="0"
                                max=move || total().to_string()
                                prop:value=move || step().to_string()
                                on:input=move |event| replay.set(event_target_value(&event).parse().ok())
                            />
                        </label>
                        <button class="quiet" disabled=live on:click=move |_| replay.set(Some(step() + 1))>
                            <crate::Icon name="forward-step" />{move || t("board.next")}
                        </button>
                    </div>
                </Show>
            </section>
            <aside class="controls">
                <div class="turn" aria-live="polite">
                    <h2>{heading}</h2>
                </div>
                <Show when=active>
                    <p>
                        {move || tf("board.hint", &[("length", &line_length(count()))])}
                    </p>
                </Show>
                {move || next_card().map(|card| view! {
                    <div class="hand"><Face card=card label=if local {
                        tf("board.theirCard", &[
                            ("name", &players.with(|players| players[turn()].name.clone())),
                            ("card", &card_name(card)),
                        ])
                    } else {
                        tf("board.yourCard", &[("card", &card_name(card))])
                    } /></div>
                })}
                <ul class="players" aria-label=move || t("board.players")>
                    {move || players.get().into_iter().enumerate().map(|(seat_index, player)| {
                        let wins = table.with(|table| round_wins(&table.rounds, seat_index));
                        let cards = table.with(|table| table.deck_sizes.get(seat_index).copied().unwrap_or(0));
                        let you = me.with(|me| me.as_ref() == Some(&player.id));
                        view! {
                            <li>
                                <span class="markers">
                                    {colors_of(count(), seat_index).into_iter().map(|color| view! { <Marker color=color /> }).collect_view()}
                                </span>
                                {player.name}
                                {move || you.then(|| t("board.you"))}
                                {move || present.and_then(|present| present.with(|present| {
                                    present.iter().find(|peer| peer.id == player.id).map(|peer| peer.voice)
                                })).map(|voice| {
                                    let label = move || t(if voice { "presence.inVoice" } else { "presence.here" });
                                    view! { <span class="here" class:talking=voice role="img" aria-label=label title=label></span> }
                                })}
                                <span>{move || tf("board.standing", &[("wins", &wins), ("needed", &ROUNDS_TO_WIN), ("cards", &cards)])}</span>
                            </li>
                        }
                    }).collect_view()}
                </ul>
                {extra.map(|extra| extra.run())}
                <Show when=move || count() == 3>
                    <p>{move || tf("board.neutral", &[("color", &color_name(3))])}</p>
                </Show>
                <Show when=move || table.with(|table| !table.rounds.is_empty())>
                    <ol class="round-log" aria-label=move || t("board.rounds")>
                        {move || table.with(|table| players.with(|players| {
                            table.rounds.iter().enumerate().map(|(index, round)| view! { <li>{describe_round(round, index, players)}</li> }).collect_view()
                        }))}
                    </ol>
                </Show>
            </aside>
        </div>
    }
}

fn empty_table() -> Table {
    Table {
        board: vec![None; SIZE * SIZE],
        turn: 0,
        rounds: Vec::new(),
        deck_sizes: Vec::new(),
        next_card: None,
        moves: Vec::new(),
    }
}
