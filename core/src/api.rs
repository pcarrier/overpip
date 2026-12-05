//! What the Flower module's methods answer.

use alloc::string::String;
use alloc::vec::Vec;

use crate::rules::{Card, RecordedMove, Round};
use crate::wire;

pub const NICKNAME_MAX: usize = 32;
/// Games per listing page; the browser asks for more pages by raising its limit.
pub const PAGE_SIZE: u32 = 25;

wire! {
    pub struct Account {
        pub id: String,
        pub name: String,
        /// Whether the account has a passkey.
        pub registered: bool,
    }

    /// A seat, under the player's current nickname.
    pub struct Player {
        pub id: String,
        pub name: String,
    }

    #[derive(Copy, Eq)]
    pub enum Status {
        Waiting,
        Playing,
        Finished,
    }

    pub struct Summary {
        pub id: String,
        pub capacity: u8,
        pub players: Vec<Player>,
        pub status: Status,
        pub winner: Option<u8>,
    }

    pub struct Listing {
        pub items: Vec<Summary>,
        /// Whether a higher limit would show more.
        pub more: bool,
    }

    /// The table as one viewer may see it.
    pub struct Table {
        pub board: Vec<Option<Card>>,
        pub turn: u8,
        pub rounds: Vec<Round>,
        pub deck_sizes: Vec<u16>,
        /// The viewer's revealed card, on their turn only.
        pub next_card: Option<Card>,
        /// Every move, once the game is finished; empty before.
        pub moves: Vec<RecordedMove>,
    }

    pub struct MatchView {
        pub summary: Summary,
        /// Absent until every seat is taken.
        pub table: Option<Table>,
    }

    /// Someone on a game page, under their current nickname.
    pub struct Present {
        pub id: String,
        pub name: String,
        /// Whether they are in the voice chat.
        pub voice: bool,
    }

    /// A new session: the account and the bearer token that signs into it.
    pub struct SignedIn {
        pub account: Account,
        pub token: String,
    }
}
