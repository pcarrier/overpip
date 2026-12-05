//! The home page: offer a game, join or watch open ones, replay finished ones.

use leptos::prelude::*;
use overpip_core::api::{Listing, PAGE_SIZE, Status, Summary};
use overpip_core::rules::PLAYER_COUNTS;
use serde_json::json;

use crate::api;
use crate::i18n::{t, tf};
use crate::session::{Page, PageLink, Session};

pub fn names(entry: &Summary) -> String {
    entry
        .players
        .iter()
        .map(|player| player.name.as_str())
        .collect::<Vec<_>>()
        .join(" · ")
}

/// A listing that stays current, and grows a page at a time.
fn listing(method: &'static str) -> (ReadSignal<Listing>, RwSignal<u32>) {
    let session = Session::get();
    let (items, set_items) = signal(Listing {
        items: Vec::new(),
        more: false,
    });
    let limit = RwSignal::new(PAGE_SIZE);
    api::follow(
        method,
        move || session.token.get().map(|_| json!({ "limit": limit.get() })),
        move |listing| set_items.set(listing),
        move |failure| session.report(failure),
    );
    (items, limit)
}

#[component]
pub fn Lobby() -> impl IntoView {
    let session = Session::get();
    let (open, open_limit) = listing("lobby");
    let (finished, finished_limit) = listing("history");
    let mine = RwSignal::new(None::<Vec<Summary>>);
    api::follow(
        "my_games",
        move || {
            mine.set(None);
            session.token.get().map(|_| json!({}))
        },
        move |games| mine.set(Some(games)),
        move |failure| session.report(failure),
    );
    let capacity = RwSignal::new(2u8);
    let offer = move |_| {
        session.act(async move {
            let id: String =
                api::mutate("offer", json!({ "capacity": capacity.get_untracked() })).await?;
            session.navigate(Page::Game(id));
            Ok(())
        })
    };
    let quick = move |_| {
        session.act(async move {
            let id: String =
                api::mutate("quick", json!({ "capacity": capacity.get_untracked() })).await?;
            session.navigate(Page::Game(id));
            Ok(())
        })
    };
    let other_games = move || {
        let me = session.me();
        open.get()
            .items
            .into_iter()
            .filter(|entry| {
                !entry
                    .players
                    .iter()
                    .any(|player| Some(&player.id) == me.as_ref())
            })
            .collect::<Vec<_>>()
    };

    view! {
        <div class="mode-heading">
            <h1>{move || t("lobby.title")}</h1>
            <p>{move || t("lobby.text")}</p>
        </div>
        <div class="lobby-grid">
            <section class="panel lobby">
                <h2>{move || t("lobby.yours")}</h2>
                {move || match mine.get() {
                    None => view! { <p class="empty" role="status">{move || t("lobby.loadingYours")}</p> }.into_any(),
                    Some(games) if games.is_empty() => view! { <p class="empty">{move || t("lobby.noneYours")}</p> }.into_any(),
                    Some(games) => view! {
                        <ul class="room-list">
                            {games.into_iter().map(|entry| view! { <ActiveGame entry=entry action="lobby.resume" /> }).collect_view()}
                        </ul>
                    }.into_any(),
                }}
                <div class="offer">
                    <div class="segments" role="group" aria-label=move || t("lobby.playerCount")>
                        {PLAYER_COUNTS.map(|count| view! {
                            <button
                                aria-pressed=move || if capacity.get() == count { "true" } else { "false" }
                                on:click=move |_| capacity.set(count)
                            >
                                {count}<span>{move || t("lobby.players")}</span>
                            </button>
                        }).into_iter().collect_view()}
                    </div>
                    <div class="offer-actions">
                        <button class="primary" disabled=move || session.account.with(Option::is_none) || session.busy.get() on:click=quick>
                            <crate::Icon name="magnifying-glass" />
                            {move || t("lobby.quick")}
                        </button>
                        <button class="quiet" disabled=move || session.account.with(Option::is_none) || session.busy.get() on:click=offer>
                            <crate::Icon name="user-plus" />
                            {move || t("lobby.create")}
                        </button>
                    </div>
                </div>
            </section>
            <section class="panel">
                <h2>{move || t("lobby.public")}</h2>
                <Show
                    when=move || !other_games().is_empty()
                    fallback=|| view! { <p class="empty">{move || t("lobby.noOthers")}</p> }
                >
                    <ul class="room-list">
                        {move || other_games().into_iter().map(|entry| {
                            let action = if entry.status == Status::Playing { "lobby.watch" } else { "lobby.view" };
                            view! { <ActiveGame entry=entry action=action /> }
                        }).collect_view()}
                    </ul>
                </Show>
                <Show when=move || open.with(|listing| listing.more)>
                    <button class="quiet more" on:click=move |_| open_limit.update(|limit| *limit += PAGE_SIZE)>{move || t("lobby.more")}</button>
                </Show>
            </section>
            <section class="panel archive">
                <div class="panel-head"><h2>{move || t("lobby.history")}</h2></div>
                <Show
                    when=move || finished.with(|listing| !listing.items.is_empty())
                    fallback=|| view! { <p class="empty">{move || t("lobby.noHistory")}</p> }
                >
                    <ul class="room-list">
                        {move || finished.get().items.into_iter().map(|entry| {
                            let outcome = entry.winner.map_or_else(
                                || t("lobby.finished"),
                                |winner| tf("lobby.won", &[("name", &entry.players[usize::from(winner)].name)]),
                            );
                            view! {
                                <li>
                                    <div><strong>{outcome}</strong><small>{names(&entry)}</small></div>
                                    <PageLink page=Page::Game(entry.id.clone()) class="quiet"><crate::Icon name="rotate" />{move || t("lobby.replay")}</PageLink>
                                </li>
                            }
                        }).collect_view()}
                    </ul>
                </Show>
                <Show when=move || finished.with(|listing| listing.more)>
                    <button class="quiet more" on:click=move |_| finished_limit.update(|limit| *limit += PAGE_SIZE)>{move || t("lobby.older")}</button>
                </Show>
            </section>
        </div>
    }
}

#[component]
/// A game listed with a link labeled by the translation key `action`.
fn ActiveGame(entry: Summary, action: &'static str) -> impl IntoView {
    view! {
        <li>
            <div>
                <strong>{move || tf("game.title", &[("count", &entry.capacity)])}</strong>
                <small>{format!("{} · {}/{}", names(&entry), entry.players.len(), entry.capacity)}</small>
            </div>
            <PageLink page=Page::Game(entry.id) class="quiet">
                <crate::Icon name=if action == "lobby.resume" { "play" } else { "eye" } />
                {move || t(action)}
            </PageLink>
        </li>
    }
}
