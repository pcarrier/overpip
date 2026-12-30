//! App-wide state: the session, the current page, and one action at a time.

use leptos::prelude::*;
use leptos::task::spawn_local;
use overpip_core::api::{Account, SignedIn};
use serde_json::json;

use crate::api::{self, ApiError};

#[derive(Clone, Copy)]
pub struct Session {
    pub token: RwSignal<Option<String>>,
    pub account: RwSignal<Option<Account>>,
    pub page: RwSignal<Page>,
    pub busy: RwSignal<bool>,
    pub error: RwSignal<Option<String>>,
}

/// What the app shows, one per address.
#[derive(Clone, Debug, PartialEq)]
pub enum Page {
    Home,
    Online,
    Rules,
    /// An online game, by ID.
    Game(String),
    /// A game played on this device.
    Local,
}

impl Page {
    /// The page in the address bar.
    pub fn current() -> Page {
        let path = web_sys::window()
            .and_then(|window| window.location().pathname().ok())
            .unwrap_or_default();
        if path == "/local" {
            return Page::Local;
        }
        if path == "/online" {
            return Page::Online;
        }
        if path == "/rules" {
            return Page::Rules;
        }
        path.strip_prefix("/games/")
            .filter(|id| !id.is_empty() && !id.contains('/'))
            .map_or(Page::Home, |id| Page::Game(id.into()))
    }

    pub fn path(&self) -> String {
        match self {
            Page::Home => String::from("/"),
            Page::Online => String::from("/online"),
            Page::Rules => String::from("/rules"),
            Page::Game(id) => format!("/games/{id}"),
            Page::Local => String::from("/local"),
        }
    }

    pub fn is_online(&self) -> bool {
        matches!(self, Page::Online | Page::Game(_))
    }
}

impl Session {
    pub fn new() -> Session {
        Session {
            token: RwSignal::new(api::stored_token()),
            account: RwSignal::new(None),
            page: RwSignal::new(Page::current()),
            busy: RwSignal::new(false),
            error: RwSignal::new(None),
        }
    }

    pub fn get() -> Session {
        expect_context()
    }

    pub fn me(self) -> Option<String> {
        self.account
            .with(|account| account.as_ref().map(|account| account.id.clone()))
    }

    pub fn sign_in(self, signed_in: SignedIn) {
        api::store_token(Some(&signed_in.token));
        self.account.set(Some(signed_in.account));
        self.token.set(Some(signed_in.token));
    }

    /// Drop a session the server no longer accepts; a new guest follows.
    pub fn forget(self) {
        api::store_token(None);
        self.account.set(None);
        self.token.set(None);
    }

    /// Start over as a new guest.
    pub async fn become_guest(self) -> Result<(), ApiError> {
        let signed_in: SignedIn = api::mutate_public("guest", json!({})).await?;
        // Another tab may have signed in while the request was in flight.
        if api::stored_token().is_none() {
            self.sign_in(signed_in);
        }
        Ok(())
    }

    pub fn report(self, failure: ApiError) {
        if failure.signed_out() {
            self.forget();
        } else {
            self.error.set(Some(crate::i18n::error(&failure)));
        }
    }

    /// Run one user action at a time, reporting its failure.
    pub fn act(self, task: impl Future<Output = Result<(), ApiError>> + 'static) {
        if self.busy.get_untracked() {
            return;
        }
        self.busy.set(true);
        self.error.set(None);
        spawn_local(async move {
            if let Err(failure) = task.await {
                self.report(failure);
            }
            self.busy.set(false);
        });
    }

    /// Open a page and record it in the browser history.
    pub fn navigate(self, page: Page) {
        if self.page.get_untracked() == page {
            return;
        }
        if let Some(window) = web_sys::window() {
            _ = window.history().and_then(|history| {
                history.push_state_with_url(&wasm_bindgen::JsValue::NULL, "", Some(&page.path()))
            });
        }
        self.error.set(None);
        self.page.set(page);
        if let Some(window) = web_sys::window() {
            window.scroll_to_with_x_and_y(0.0, 0.0);
        }
    }
}

/// A link that opens a page in place, unless modified to open elsewhere.
#[component]
pub fn PageLink(
    page: Page,
    #[prop(optional, into)] class: String,
    children: Children,
) -> impl IntoView {
    let href = page.path();
    let session = Session::get();
    let current = page.clone();
    let open = move |event: leptos::ev::MouseEvent| {
        if event.meta_key() || event.ctrl_key() || event.shift_key() || event.alt_key() {
            return;
        }
        event.prevent_default();
        session.navigate(page.clone());
    };
    view! {
        <a class=class href=href
            aria-current=move || (session.page.get() == current).then_some("page")
            on:click=open
        >{children()}</a>
    }
}
