//! Overpip in the browser: a Leptos app over the Flower module's methods.

mod account;
mod api;
mod board;
mod bot_controls;
mod cards;
mod i18n;
mod lobby;
mod local;
mod passkey;
mod presence;
mod rules_view;
mod session;
mod voice;

use leptos::ev;
use leptos::prelude::*;
use leptos::task::spawn_local;
use overpip_core::api::{Account, MatchView};
use overpip_core::rules::Card;
use serde_json::json;

use account::AccountPanel;
use board::Board;
use cards::Face;
use i18n::{LanguageMenu, t, tf};
use lobby::{Lobby, names};
use local::LocalPage;
use presence::{PresenceBar, Room};
use rules_view::Rules;
use session::{Page, PageLink, Session};

fn main() {
    console_error_panic_hook::set_once();
    leptos::mount::mount_to_body(App);
}

#[component]
fn App() -> impl IntoView {
    let session = Session::new();
    provide_context(session);

    let online = Memo::new(move |_| session.page.with(Page::is_online));
    // Local play can start without contacting the server.
    Effect::new(move |_| {
        if online.get() && session.token.with(Option::is_none) {
            spawn_local(async move {
                if let Err(failure) = session.become_guest().await {
                    session.report(failure);
                }
            });
        }
    });
    api::follow(
        "me",
        move || {
            online
                .get()
                .then(|| session.token.get().map(|_| json!({})))
                .flatten()
        },
        move |account: Account| session.account.set(Some(account)),
        move |failure| session.report(failure),
    );
    // Follow sign-ins and sign-outs from other tabs.
    let storage = window_event_listener(ev::storage, move |event| {
        if event.key().as_deref() == Some(api::TOKEN_KEY) {
            session.account.set(None);
            session.token.set(event.new_value());
        }
    });
    // Follow browser back and forward navigation.
    let history = window_event_listener(ev::popstate, move |_| {
        let page = Page::current();
        if page != session.page.get_untracked() {
            session.error.set(None);
            session.page.set(page);
        }
    });
    on_cleanup(move || {
        storage.remove();
        history.remove();
    });

    let panel = RwSignal::new(false);
    let draft = RwSignal::new(String::new());
    let toggle_panel = move |_| {
        if !panel.get_untracked() {
            draft.set(session.account.with_untracked(|account| {
                account.as_ref().map(|a| a.name.clone()).unwrap_or_default()
            }));
        }
        panel.update(|open| *open = !*open);
    };
    let account_label = move || {
        session.account.with(|account| match account {
            Some(account) if account.registered => account.name.clone(),
            _ => t("nav.account"),
        })
    };

    i18n::follow_document_language();

    view! {
        <main>
            <header>
                <PageLink page=Page::Home class="brand">
                    <span class="brand-mark" aria-hidden="true"><i></i><i></i><i></i><i></i></span>
                    "Overpip"
                </PageLink>
                <nav aria-label=move || t("nav.main")>
                    <PageLink page=Page::Local>{move || t("home.localTitle")}</PageLink>
                    <PageLink page=Page::Online>{move || t("home.onlineTitle")}</PageLink>
                    <Show when=move || online.get()>
                        <button class="quiet" disabled=move || session.account.with(Option::is_none) on:click=toggle_panel>
                            {account_label}
                        </button>
                    </Show>
                    <LanguageMenu />
                </nav>
            </header>
            <Show when=move || online.get() && panel.get()>
                <AccountPanel open=panel draft=draft />
            </Show>
            {move || session.error.get().map(|message| view! {
                <p class="error" role="alert">
                    {message}" "
                    <button class="text-button" on:click=move |_| session.error.set(None)>{move || t("nav.dismiss")}</button>
                </p>
            })}
            <div class="page-content">
                {move || match session.page.get() {
                    Page::Game(id) => view! { <GamePage id=id /> }.into_any(),
                    Page::Local => view! { <LocalPage /> }.into_any(),
                    Page::Online => view! { <Lobby /> }.into_any(),
                    Page::Rules => view! { <Rules /> }.into_any(),
                    Page::Home => view! { <Home /> }.into_any(),
                }}
                <footer class="site-footer">
                    <a id="install" href="#install">
                        <Icon name="download" />
                        {move || t("nav.install")}
                    </a>
                    <Show when=move || session.page.get() != Page::Rules>
                        <PageLink page=Page::Rules>
                            <Icon name="book-open" />
                            {move || t("nav.howToPlay")}
                        </PageLink>
                    </Show>
                    <a href="https://github.com/pcarrier/overpip">
                        <Icon name="github" />
                        {move || t("nav.code")}
                    </a>
                </footer>
            </div>
        </main>
    }
}

#[component]
fn Icon(name: &'static str) -> impl IntoView {
    view! {
        <svg class="action-icon" aria-hidden="true" focusable="false">
            <use_ href=format!("/assets/action-icons.svg#{name}")/>
        </svg>
    }
}

#[component]
fn Home() -> impl IntoView {
    let cards = [(0, 2), (1, 7), (2, 3), (3, 8)]
        .map(|(color, rank)| view! { <Face card=Card { color, rank } /> });
    view! {
        <section class="intro">
            <h1>{move || t("home.title")}</h1>
            <div class="intro-copy">
                <p>{move || t("home.pitch")}</p>
                <div class="punto-credit">
                    <p>
                        {move || {
                            let credit = t("home.puntoCredit");
                            let (before, after) = credit.split_once("{punto}").unwrap_or((&credit, ""));
                            view! {
                                {before.to_owned()}
                                <a href="https://www.gamefactory-games.com/de/spiele/646214">"Punto"</a>
                                {after.to_owned()}
                            }
                        }}
                    </p>
                    <p>
                        <a href="https://play.google.com/store/apps/details?id=com.sappicmind.punto.lite&hl=de">
                            {move || t("home.puntoApp")}
                        </a>
                    </p>
                </div>
            </div>
            <div class="intro-cards" aria-hidden="true">{cards.into_iter().collect_view()}</div>
        </section>
        <div class="play-modes">
            <section class="panel play-mode local-mode">
                <h2>{move || t("home.localTitle")}</h2>
                <p>{move || t("home.localText")}</p>
                <PageLink page=Page::Local class="primary">
                    <Icon name="house" />
                    {move || t(if local::has_saved_game() { "home.continue" } else { "home.setUp" })}
                </PageLink>
            </section>
            <section class="panel play-mode online-mode">
                <h2>{move || t("home.onlineTitle")}</h2>
                <p>{move || t("home.onlineText")}</p>
                <PageLink page=Page::Online class="primary">
                    <Icon name="users" />{move || t("home.openLobby")}
                </PageLink>
            </section>
        </div>
    }
}

#[component]
fn GamePage(id: String) -> impl IntoView {
    let session = Session::get();
    let game = RwSignal::new(None::<MatchView>);
    let room = Room::new(id.clone());
    provide_context(room);
    let id = StoredValue::new(id);
    api::follow(
        "game",
        move || session.token.get().map(|_| json!({ "id": id.get_value() })),
        move |view| game.set(Some(view)),
        move |failure| session.report(failure),
    );
    let loaded = move || game.with(Option::is_some);
    let dealt = move || game.with(|game| game.as_ref().is_some_and(|game| game.table.is_some()));
    let seated = Signal::derive(move || {
        game.with(|game| {
            game.as_ref()
                .map(|game| {
                    game.summary
                        .players
                        .iter()
                        .map(|player| player.id.clone())
                        .collect()
                })
                .unwrap_or_default()
        })
    });
    let play = Callback::new(move |index: u16| {
        session.act(async move {
            api::mutate::<()>("play", json!({ "id": id.get_value(), "index": index })).await
        })
    });

    view! {
        <section class="match">
            <PageLink page=Page::Online class="back">{move || t("game.back")}</PageLink>
            <Show
                when=loaded
                fallback=move || view! { <p>{move || t(if session.error.with(Option::is_some) { "game.unavailable" } else { "game.loading" })}</p> }
            >
                <Show when=dealt fallback=move || view! { <Waiting game=game id=id.get_value() seated=seated /> }>
                    <Board
                        game=Signal::derive(move || game.get().expect("shown once loaded"))
                        me=Signal::derive(move || session.me())
                        busy=session.busy.into()
                        on_play=play
                        present=room.present.into()
                        extra=ViewFn::from(move || view! { <PresenceBar seated=seated /> })
                    />
                </Show>
            </Show>
        </section>
    }
}

/// A game still filling its seats.
#[component]
fn Waiting(
    game: RwSignal<Option<MatchView>>,
    id: String,
    seated: Signal<Vec<String>>,
) -> impl IntoView {
    let session = Session::get();
    let summary = move || {
        game.with(|game| game.as_ref().map(|game| game.summary.clone()))
            .expect("shown once loaded")
    };
    let is_seated = move || {
        let me = session.me();
        seated.with(|seated| me.is_some_and(|me| seated.contains(&me)))
    };
    let join = move |_| {
        let id = id.clone();
        session.act(async move { api::mutate::<()>("join", json!({ "id": id })).await })
    };
    view! {
        <div class="waiting panel">
            <h1>{move || tf("game.title", &[("count", &summary().capacity)])}</h1>
            <p>{move || {
                let summary = summary();
                tf("game.seats", &[
                    ("filled", &summary.players.len()),
                    ("capacity", &summary.capacity),
                    ("names", &names(&summary)),
                ])
            }}</p>
            <Show
                when=move || !is_seated()
                fallback=|| view! { <p role="status">{move || t("game.waiting")}</p> }
            >
                <button class="primary" disabled=move || session.busy.get() || session.account.with(Option::is_none) on:click=join.clone()>
                    <Icon name="right-to-bracket" />
                    {move || t("game.join")}
                </button>
            </Show>
            <PresenceBar seated=seated />
        </div>
    }
}
