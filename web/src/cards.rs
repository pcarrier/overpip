//! Card faces: dice-style pips, with a pip shape per color so colors never
//! rely on hue alone.

use leptos::prelude::*;
use overpip_core::rules::Card;

use crate::i18n::color_name;

pub const TONES: [&str; 4] = ["ember", "gold", "azure", "violet"];

/// Pip cells (0–8, row-major in a 3×3 grid) for each value.
const PIPS: [&[u8]; 9] = [
    &[4],
    &[0, 8],
    &[0, 4, 8],
    &[0, 2, 6, 8],
    &[0, 2, 4, 6, 8],
    &[0, 2, 3, 5, 6, 8],
    &[0, 2, 3, 4, 5, 6, 8],
    &[0, 1, 2, 3, 5, 6, 7, 8],
    &[0, 1, 2, 3, 4, 5, 6, 7, 8],
];

/// A card face. Decorative unless given a `label`.
#[component]
pub fn Face(card: Card, #[prop(optional, into)] label: Option<String>) -> impl IntoView {
    let pips = PIPS[usize::from(card.rank) - 1].iter().map(|&cell| {
        // The grid has a margin track on each side, so pips start at row and column 2.
        let area = format!("grid-area: {} / {}", cell / 3 + 2, cell % 3 + 2);
        view! { <i style=area></i> }
    });
    view! {
        <span
            class=format!("face {}", TONES[usize::from(card.color)])
            role=label.is_some().then_some("img")
            aria-hidden=label.is_none().then_some("true")
            aria-label=label
        >
            {pips.collect_view()}
        </span>
    }
}

/// A player's color, as a single pip.
#[component]
pub fn Marker(color: u8) -> impl IntoView {
    view! { <span class=format!("marker {}", TONES[usize::from(color)]) title=move || color_name(color)></span> }
}

/// A row of decorative cards of one color.
#[component]
pub fn Cards(color: u8, ranks: &'static [u8]) -> impl IntoView {
    ranks
        .iter()
        .map(|&rank| view! { <Face card=Card { color, rank } /> })
        .collect_view()
}
