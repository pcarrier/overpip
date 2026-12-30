//! Games: offering, joining and playing them, and the lobby and history listings.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use flower_sdk::{
    FlowerType, MutationCtx, QueryCtx, ReadCtx, Result, collection, fail, mutation, query,
};
use overpip_core::api::{Account, Listing, MatchView, PAGE_SIZE, Player, Status, Summary, Table};
use overpip_core::rules::{Game, PLAYER_COUNTS, RecordedMove};

use crate::accounts::{account, account_if_present};
use crate::auth::{caller, viewer};
use crate::random_hex;

#[derive(FlowerType, Clone, Debug, PartialEq)]
pub struct Match {
    pub id: String,
    pub capacity: u8,
    /// Seats in join order, with the nickname each player had when joining.
    pub players: Vec<Player>,
    pub status: Status,
    pub game: Option<Game>,
    pub moves: Vec<RecordedMove>,
    pub created_at: f64,
    pub finished_at: Option<f64>,
}

#[collection(name = "matches", key = String, value = Match)]
pub struct Matches;

/// Open and running games, oldest first: match IDs keyed by creation time.
#[collection(name = "lobby", key = String, value = String)]
pub struct Lobby;

/// Finished games, newest first: match IDs keyed by inverted finishing time.
#[collection(name = "history", key = String, value = String)]
pub struct History;

const MAX_LIMIT: u32 = 4 * PAGE_SIZE;

fn lobby_key(game: &Match) -> String {
    format!("{:015}:{}", game.created_at as u64, game.id)
}

fn history_key(game: &Match, finished_at: f64) -> String {
    format!(
        "{:015}:{}",
        999_999_999_999_999 - finished_at as u64,
        game.id
    )
}

fn load(ctx: &mut impl ReadCtx, id: &String) -> Result<Match> {
    Matches::get(ctx, id)?.ok_or_else(|| fail("NOT_FOUND", "Game not found."))
}

fn active_games(ctx: &mut impl ReadCtx, account: &str) -> Result<Vec<Match>> {
    let mut games = Vec::new();
    let mut cursor = None;
    loop {
        let page = Lobby::page(ctx, MAX_LIMIT, cursor.as_deref())?;
        for row in page.rows {
            let game = load(ctx, &row.value)?;
            if game.players.iter().any(|seat| seat.id == account) {
                games.push(game);
            }
        }
        cursor = page.cursor;
        if cursor.is_none() {
            return Ok(games);
        }
    }
}

/// Reassign guest seats in place, keeping each seat's cards and turn order.
pub fn reconnect_guest_games(
    ctx: &mut MutationCtx<'_, '_>,
    guest: &str,
    account: &Account,
) -> Result<()> {
    for mut game in active_games(ctx, guest)? {
        if game.players.iter().any(|seat| seat.id == account.id) {
            continue;
        }
        if let Some(seat) = game.players.iter_mut().find(|seat| seat.id == guest) {
            seat.id.clone_from(&account.id);
            seat.name.clone_from(&account.name);
            Matches::set(ctx, &game.id, &game)?;
        }
    }
    Ok(())
}

/// Store a game and keep the lobby and history listings in step with its status.
fn save(ctx: &mut MutationCtx<'_, '_>, game: &Match) -> Result<()> {
    Matches::set(ctx, &game.id, game)?;
    match game.finished_at {
        None => Lobby::set(ctx, &lobby_key(game), &game.id),
        Some(finished_at) => {
            Lobby::delete(ctx, &lobby_key(game))?;
            History::set(ctx, &history_key(game, finished_at), &game.id)
        }
    }
}

/// Host entropy for shuffling, drawn up front because the rules take a plain
/// closure. 1,024 bytes cover 256 draws; one call shuffles at most 90 cards.
struct Entropy {
    bytes: Vec<u8>,
    used: usize,
}

impl Entropy {
    fn draw(ctx: &mut MutationCtx<'_, '_>) -> Result<Entropy> {
        Ok(Entropy {
            bytes: ctx.crypto().random_bytes(1024)?,
            used: 0,
        })
    }

    /// Uniform in `0..n`, up to a bias of n / 2³², which is negligible here.
    fn below(&mut self, n: usize) -> usize {
        let chunk: [u8; 4] = self.bytes[self.used..][..4]
            .try_into()
            .expect("entropy exhausted");
        self.used += 4;
        u32::from_le_bytes(chunk) as usize % n
    }
}

fn check_capacity(capacity: u8) -> Result<()> {
    if PLAYER_COUNTS.contains(&capacity) {
        return Ok(());
    }
    Err(fail(
        "INVALID_CAPACITY",
        "Choose two, three, or four players.",
    ))
}

/// Open a game with `host` in the first seat.
fn create(ctx: &mut MutationCtx<'_, '_>, host: Account, capacity: u8) -> Result<String> {
    let game = Match {
        id: random_hex(ctx, 16)?,
        capacity,
        players: Vec::from([Player {
            id: host.id,
            name: host.name,
        }]),
        status: Status::Waiting,
        game: None,
        moves: Vec::new(),
        created_at: ctx.now()?,
        finished_at: None,
    };
    save(ctx, &game)?;
    Ok(game.id)
}

/// Seat `player`, dealing as soon as the last seat is taken.
fn seat(ctx: &mut MutationCtx<'_, '_>, mut game: Match, player: Account) -> Result<()> {
    if game.players.iter().any(|seat| seat.id == player.id) {
        return Ok(());
    }
    if game.status != Status::Waiting {
        return Err(fail("STARTED", "This game has already started."));
    }
    game.players.push(Player {
        id: player.id,
        name: player.name,
    });
    if game.players.len() == usize::from(game.capacity) {
        let mut entropy = Entropy::draw(ctx)?;
        game.game = Some(Game::new(game.players.len(), &mut |n| entropy.below(n)));
        game.status = Status::Playing;
    }
    save(ctx, &game)
}

#[mutation(http)]
pub fn offer(ctx: &mut MutationCtx<'_, '_>, capacity: u8) -> Result<String> {
    check_capacity(capacity)?;
    let host = caller(ctx)?.account;
    let host = account(ctx, &host)?;
    create(ctx, host, capacity)
}

/// Take a seat; the game deals as soon as the last seat is taken.
#[mutation(http)]
pub fn join(ctx: &mut MutationCtx<'_, '_>, id: String) -> Result<()> {
    let player = caller(ctx)?.account;
    let player = account(ctx, &player)?;
    let game = load(ctx, &id)?;
    seat(ctx, game, player)
}

/// Join the oldest open game of `capacity` the caller isn't seated in, or
/// else offer a new one. A caller already waiting at such a table gets it
/// back rather than a second one. Returns the game's ID.
#[mutation(http)]
pub fn quick(ctx: &mut MutationCtx<'_, '_>, capacity: u8) -> Result<String> {
    check_capacity(capacity)?;
    let player = caller(ctx)?.account;
    let player = account(ctx, &player)?;
    let mut open = None;
    let mut cursor = None;
    loop {
        let page = Lobby::page(ctx, MAX_LIMIT, cursor.as_deref())?;
        for row in page.rows {
            let game = load(ctx, &row.value)?;
            if game.status != Status::Waiting || game.capacity != capacity {
                continue;
            }
            if game.players.iter().any(|seat| seat.id == player.id) {
                return Ok(game.id);
            }
            open.get_or_insert(game);
        }
        cursor = page.cursor;
        if cursor.is_none() {
            break;
        }
    }
    match open {
        Some(game) => {
            let id = game.id.clone();
            seat(ctx, game, player)?;
            Ok(id)
        }
        None => create(ctx, player, capacity),
    }
}

#[mutation(http)]
pub fn play(ctx: &mut MutationCtx<'_, '_>, id: String, index: u16) -> Result<()> {
    let player = caller(ctx)?.account;
    let mut game = load(ctx, &id)?;
    let seat = game.players.iter().position(|seat| seat.id == player);
    let table = game.game.as_mut().filter(|table| table.winner.is_none());
    let Some(table) = table.filter(|table| seat == Some(usize::from(table.turn))) else {
        return Err(fail("NOT_YOUR_TURN", "It is not your turn."));
    };
    let card = table
        .next_card()
        .ok_or_else(|| fail("NO_CARD", "You have no card to play."))?;
    let (mover, round) = (table.turn, table.rounds.len() as u16);
    let mut entropy = Entropy::draw(ctx)?;
    table
        .play(usize::from(index), &mut |n| entropy.below(n))
        .map_err(|illegal| fail("ILLEGAL_MOVE", illegal.message()))?;
    let finished = table.winner.is_some();
    game.moves.push(RecordedMove {
        player: mover,
        index,
        card,
        round,
    });
    if finished {
        game.status = Status::Finished;
        game.finished_at = Some(ctx.now()?);
    }
    save(ctx, &game)
}

/// Seats under each player's current nickname, so renames show everywhere at once.
fn current_players(ctx: &mut impl ReadCtx, players: &[Player]) -> Result<Vec<Player>> {
    players
        .iter()
        .map(|seat| {
            let name = account_if_present(ctx, &seat.id)?
                .map_or_else(|| seat.name.clone(), |account| account.name);
            Ok(Player {
                id: seat.id.clone(),
                name,
            })
        })
        .collect()
}

fn summary(ctx: &mut impl ReadCtx, game: &Match) -> Result<Summary> {
    Ok(Summary {
        id: game.id.clone(),
        capacity: game.capacity,
        players: current_players(ctx, &game.players)?,
        status: game.status,
        winner: game.game.as_ref().and_then(|table| table.winner),
    })
}

/// The first `limit` games of a listing, and whether there are more.
fn listing(ctx: &mut QueryCtx<'_, '_>, finished: bool, limit: u32) -> Result<Listing> {
    let limit = limit.clamp(1, MAX_LIMIT);
    let page = if finished {
        History::page(ctx, limit + 1, None)?
    } else {
        Lobby::page(ctx, limit + 1, None)?
    };
    let more = page.rows.len() > limit as usize;
    let items = page
        .rows
        .iter()
        .take(limit as usize)
        .map(|row| {
            let game = load(ctx, &row.value)?;
            summary(ctx, &game)
        })
        .collect::<Result<_>>()?;
    Ok(Listing { items, more })
}

#[query(http, access = public)]
pub fn lobby(ctx: &mut QueryCtx<'_, '_>, limit: u32) -> Result<Listing> {
    listing(ctx, false, limit)
}

#[query(http)]
pub fn my_games(ctx: &mut QueryCtx<'_, '_>) -> Result<Vec<Summary>> {
    let account = caller(ctx)?.account;
    active_games(ctx, &account)?
        .iter()
        .map(|game| summary(ctx, game))
        .collect()
}

#[query(http, access = public)]
pub fn history(ctx: &mut QueryCtx<'_, '_>, limit: u32) -> Result<Listing> {
    listing(ctx, true, limit)
}

/// A game as the caller may see it: their own next card on their turn, and
/// the full move list once the game is over.
#[query(http, access = public)]
pub fn game(ctx: &mut QueryCtx<'_, '_>, id: String) -> Result<MatchView> {
    let viewer = viewer(ctx)?;
    let game = load(ctx, &id)?;
    let summary = summary(ctx, &game)?;
    let seat = game
        .players
        .iter()
        .position(|seat| Some(&seat.id) == viewer.as_ref());
    let finished = game.status == Status::Finished;
    let table = game.game.map(|table| Table {
        next_card: table
            .next_card()
            .filter(|_| !finished && seat == Some(usize::from(table.turn))),
        deck_sizes: table.decks.iter().map(|deck| deck.len() as u16).collect(),
        board: table.board,
        turn: table.turn,
        rounds: table.rounds,
        moves: if finished { game.moves } else { Vec::new() },
    });
    Ok(MatchView { summary, table })
}
