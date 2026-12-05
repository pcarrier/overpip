use leptos::prelude::*;
use overpip_core::rules::Card;

use crate::cards::{Cards, Face};
use crate::i18n::t;

#[component]
pub fn Rules() -> impl IntoView {
    let covered = RwSignal::new(false);
    view! {
        <section class="rules mode-heading" aria-labelledby="rules-title">
            <h1 id="rules-title">{move || t("rules.title")}</h1>
            <div class="rules-grid">
                <article>
                    <div class="example" aria-hidden="true">
                        <Cards color=0 ranks=&[5] />
                        <span class="slot"></span>
                        <span class="slot"></span>
                    </div>
                    <h3>{move || t("rules.placeTitle")}</h3>
                    <p>{move || t("rules.place")}</p>
                </article>
                <article>
                    <div class="example">
                        <button
                            class="demo"
                            aria-label=move || t("rules.tryCover")
                            aria-pressed=move || if covered.get() { "true" } else { "false" }
                            on:click=move |_| covered.update(|covered| *covered = !*covered)
                        >
                            <Show
                                when=move || covered.get()
                                fallback=|| view! { <Face card=Card { color: 0, rank: 3 } /><Face card=Card { color: 1, rank: 7 } /> }
                            >
                                <Face card=Card { color: 1, rank: 7 } />
                                <span class="slot"></span>
                            </Show>
                        </button>
                    </div>
                    <h3>{move || t("rules.coverTitle")}</h3>
                    <p>{move || t("rules.cover")}</p>
                </article>
                <article>
                    <div class="example winning-example" aria-hidden="true">
                        <Cards color=2 ranks=&[1, 8, 3, 6] />
                    </div>
                    <h3>{move || t("rules.winTitle")}</h3>
                    <p>{move || t("rules.win")}</p>
                </article>
                <article>
                    <div class="example" aria-hidden="true">
                        <Cards color=3 ranks=&[5, 4, 8] />
                    </div>
                    <h3>{move || t("rules.colorsTitle")}</h3>
                    <p>{move || t("rules.colors")}</p>
                </article>
            </div>
        </section>
    }
}
