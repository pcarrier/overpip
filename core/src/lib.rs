//! Overpip's rules and wire types, shared by the Flower module (which enforces
//! the rules) and the browser (which previews legal moves and replays games).

extern crate alloc;

pub mod api;
pub mod bot;
pub mod rules;

/// Declares types that cross the wire: stored and sent by the Flower module
/// (`flower` feature) and decoded by the browser (`serde` feature). Both
/// encodings use the Rust field names and plain strings for unit enums.
macro_rules! wire {
    ($($item:item)*) => {$(
        #[cfg_attr(feature = "flower", derive(flower_sdk::FlowerType))]
        #[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
        #[derive(Clone, Debug, PartialEq)]
        $item
    )*};
}
pub(crate) use wire;
