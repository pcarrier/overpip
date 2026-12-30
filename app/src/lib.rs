//! Overpip's Flower module: the authoritative game server.
//!
//! Browsers call its HTTP methods through the gateway with their session token
//! as a bearer credential, and watch `me`, `lobby`, `history`, `game`,
//! `presence` and `inbox` to stay current: Flower re-evaluates a watched query
//! whenever anything it read changes, nicknames included.

extern crate alloc;

mod accounts;
mod auth;
mod matches;
mod presence;
mod voice;

use flower_sdk::{App, MutationCtx, Result, crypto::hex_encode, export};

pub static APP: App = App::new(&[
    &auth::AUTHORIZATION,
    &auth::Sessions,
    &accounts::Accounts,
    &accounts::Nicknames,
    &accounts::Passkeys,
    &accounts::Ceremonies,
    &accounts::GUEST,
    &accounts::ME,
    &accounts::RENAME,
    &accounts::REGISTER_START,
    &accounts::REGISTER_FINISH,
    &accounts::LOGIN_START,
    &accounts::LOGIN_FINISH,
    &accounts::SIGN_OUT,
    &accounts::DROP_PASSKEY,
    &matches::Matches,
    &matches::Lobby,
    &matches::History,
    &matches::OFFER,
    &matches::JOIN,
    &matches::QUICK,
    &matches::PLAY,
    &matches::LOBBY,
    &matches::MY_GAMES,
    &matches::HISTORY,
    &matches::GAME,
    &presence::Presences,
    &presence::HERE,
    &presence::LEAVE,
    &presence::PRESENCE,
    &voice::Signals,
    &voice::SIGNAL,
    &voice::INBOX,
    &voice::ACK,
]);
export!(APP);

/// A fresh random identifier or secret, as hex.
fn random_hex(ctx: &mut MutationCtx<'_, '_>, bytes: u32) -> Result<alloc::string::String> {
    Ok(hex_encode(&ctx.crypto().random_bytes(bytes)?))
}
