//! The account panel: nickname, passkey creation, passkey sign-in, sign-out.

use leptos::prelude::*;
use overpip_core::api::{Account, NICKNAME_MAX, SignedIn};
use serde_json::json;

use crate::api;
use crate::i18n::t;
use crate::passkey::{self, Ceremony};
use crate::session::Session;

#[component]
pub fn AccountPanel(open: RwSignal<bool>) -> impl IntoView {
    let session = Session::get();
    let name = move || {
        session.account.with(|account| {
            account
                .as_ref()
                .map(|account| account.name.clone())
                .unwrap_or_default()
        })
    };
    let registered = move || {
        session
            .account
            .with(|account| account.as_ref().is_some_and(|account| account.registered))
    };
    // A guest may lose their nickname to a passkey while this panel is open.
    // Follow the new name unless this player is editing their own draft.
    let draft = RwSignal::new(name());
    Effect::new(move |previous: Option<Option<Account>>| {
        let current = session.account.get();
        let prior = previous.flatten();
        if let Some(account) = &current
            && prior.is_none_or(|old| {
                old.id != account.id || draft.with_untracked(|text| *text == old.name)
            })
        {
            draft.set(account.name.clone());
        }
        current
    });
    let trimmed = move || draft.with(|draft| draft.trim().to_owned());

    let save = move |event: leptos::ev::SubmitEvent| {
        event.prevent_default();
        let name = trimmed();
        session.act(async move {
            api::mutate::<Account>("rename", json!({ "name": name }))
                .await
                .map(drop)
        });
    };
    let register = move |_| {
        let name = trimmed();
        session.act(async move {
            let ceremony: Ceremony = api::mutate("register_start", json!({ "name": name })).await?;
            let response = passkey::create(&ceremony.options).await?;
            let args = json!({ "flow": ceremony.flow, "name": name, "response": response.json });
            session.sign_in(api::mutate::<SignedIn>("register_finish", args).await?);
            open.set(false);
            Ok(())
        })
    };
    let sign_in = move |_| {
        let token = api::stored_token();
        session.act(async move {
            let ceremony: Ceremony = api::mutate_public("login_start", json!({})).await?;
            let response = passkey::sign_in(&ceremony.options).await?;
            let args = json!({ "flow": ceremony.flow, "credential": response.id, "response": response.json });
            let signed_in = match api::mutate_as("login_finish", args.clone(), token).await {
                Err(error) if error.signed_out() => api::mutate_public("login_finish", args).await?,
                result => result?,
            };
            session.sign_in(signed_in);
            open.set(false);
            Ok(())
        })
    };
    let sign_out = move |_| {
        session.act(async move {
            api::mutate::<()>("sign_out", json!({})).await?;
            session.forget();
            open.set(false);
            Ok(())
        })
    };

    view! {
        <section class="account panel" aria-label=move || t("nav.account")>
            <h2 aria-live="polite">{name}</h2>
            <form on:submit=save>
                <label>
                    {move || t("account.nickname")}" "
                    <input
                        required
                        maxlength=NICKNAME_MAX.to_string()
                        prop:value=move || draft.get()
                        on:input=move |event| draft.set(event_target_value(&event))
                    />
                </label>
                <button class="primary" disabled=move || session.busy.get() || trimmed().is_empty() || trimmed() == name()>
                    {move || t("account.save")}
                </button>
            </form>
            <div class="account-actions">
                <Show
                    when=move || !registered()
                    fallback=move || view! {
                        <p>{move || t("account.reservedText")}</p>
                        <button class="quiet" disabled=move || session.busy.get() on:click=sign_out>{move || t("account.signOut")}</button>
                    }
                >
                    <p>{move || t("account.passkeyText")}</p>
                    <button class="quiet" disabled=move || session.busy.get() || trimmed().is_empty() on:click=register>
                        {move || t("account.createPasskey")}
                    </button>
                    <button class="quiet" disabled=move || session.busy.get() on:click=sign_in>{move || t("account.signIn")}</button>
                </Show>
            </div>
        </section>
    }
}
