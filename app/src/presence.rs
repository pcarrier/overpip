//! Who is on a game page. Presence is a heartbeat: each open page calls
//! `here` periodically, and a row lapses unless renewed.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use flower_sdk::{
    FlowerType, MutationCtx, QueryCtx, ReadCtx, Result, collection, fail, mutation, query,
};
use overpip_core::api::Present;

use crate::accounts::account_if_present;
use crate::auth::caller;
use crate::matches::Matches;

/// How long a heartbeat counts; pages renew well before.
const PRESENCE_MS: f64 = 50_000.0;
const PRESENCE_LIMIT: u32 = 64;
const GAME_ID_MAX: usize = 64;

#[derive(FlowerType, Clone, Debug, PartialEq)]
pub struct Presence {
    pub game: String,
    pub account: String,
    pub voice: bool,
    pub expires: f64,
}

/// Presence by `game \n account`.
#[collection(
    name = "presence",
    key = String,
    value = Presence,
    index(name = "by_game", fields(game), types(String)),
)]
pub struct Presences;

/// A plausible game ID, before looking it up.
pub fn game_id(id: &str) -> Result<String> {
    if id.is_empty() || id.len() > GAME_ID_MAX || !id.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return Err(fail("NOT_FOUND", "Game not found."));
    }
    Ok(String::from(id))
}

fn presence_key(game: &str, account: &str) -> String {
    format!("{game}\n{account}")
}

fn present(ctx: &mut impl ReadCtx, game: &str) -> Result<Vec<Presence>> {
    let page = Presences::BY_GAME
        .prefix((String::from(game),))
        .page(ctx, PRESENCE_LIMIT)?;
    Ok(page.rows.into_iter().map(|row| row.value).collect())
}

/// Announce the caller on a game page, and whether they are in the voice
/// chat. Lapsed rows of the game go at the same time.
#[mutation(http)]
pub fn here(ctx: &mut MutationCtx<'_, '_>, id: String, voice: bool) -> Result<()> {
    let game = game_id(&id)?;
    if Matches::get(ctx, &game)?.is_none() {
        return Err(fail("NOT_FOUND", "Game not found."));
    }
    let account = caller(ctx)?.account;
    let now = ctx.now()?;
    for lapsed in present(ctx, &game)?
        .into_iter()
        .filter(|row| row.expires <= now)
    {
        Presences::delete(ctx, &presence_key(&game, &lapsed.account))?;
    }
    let row = Presence {
        game: game.clone(),
        account: account.clone(),
        voice,
        expires: now + PRESENCE_MS,
    };
    Presences::set(ctx, &presence_key(&game, &account), &row)
}

#[mutation(http)]
pub fn leave(ctx: &mut MutationCtx<'_, '_>, id: String) -> Result<()> {
    let account = caller(ctx)?.account;
    Presences::delete(ctx, &presence_key(&id, &account))
}

/// Everyone on a game page, the caller included, under current nicknames.
#[query(http)]
pub fn presence(ctx: &mut QueryCtx<'_, '_>, id: String) -> Result<Vec<Present>> {
    let game = game_id(&id)?;
    let now = ctx.clock()?;
    let rows: Vec<Presence> = present(ctx, &game)?
        .into_iter()
        .filter(|row| row.expires > now)
        .collect();
    // Refresh when the first row lapses.
    let lapses = rows.iter().map(|row| row.expires).reduce(f64::min);
    ctx.changes_at(lapses)?;
    rows.into_iter()
        .map(|row| {
            let name = account_if_present(ctx, &row.account)?
                .map(|account| account.name)
                .unwrap_or_default();
            Ok(Present {
                id: row.account,
                name,
                voice: row.voice,
            })
        })
        .collect()
}
