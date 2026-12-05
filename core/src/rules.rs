//! The rules of Overpip.
//!
//! Four colors of cards valued 1 to 9, two copies each. With two players each
//! plays two colors and lines need five cards; with three, each plays one
//! color plus six cards of the fourth, neutral color; with four, one color
//! each. Lines need four cards with three or four players. A card goes next to
//! another (edge or corner) or on a lower card, within a 6×6 square. A line
//! wins the round; the winner sets aside its highest card and everything else
//! returns to its owner. A player who cannot place their card blocks the round,
//! which then goes to the most lines one card short, then the lowest total.
//! Two rounds win the game.

use alloc::collections::BTreeSet;
use alloc::vec;
use alloc::vec::Vec;

use crate::wire;

/// The largest layout, in cards per side.
pub const LIMIT: usize = 6;
/// The table is wide enough for a 6×6 layout to grow any way from the center.
pub const SIZE: usize = 2 * LIMIT - 1;
/// Where each round's first card goes.
pub const CENTER: usize = SIZE * SIZE / 2;
pub const ROUNDS_TO_WIN: usize = 2;
pub const PLAYER_COUNTS: [u8; 3] = [2, 3, 4];
pub const COLOR_NAMES: [&str; 4] = ["Ember", "Gold", "Azure", "Violet"];
/// With three players, the fourth color belongs to nobody.
const NEUTRAL: u8 = 3;
const NEUTRAL_PER_PLAYER: usize = 6;
const DIRECTIONS: [(isize, isize); 4] = [(0, 1), (1, 0), (1, 1), (1, -1)];

wire! {
    #[derive(Copy, Eq)]
    pub struct Card {
        pub color: u8,
        pub rank: u8,
    }

    #[derive(Copy, Eq)]
    pub enum Reason {
        Line,
        Blocked,
    }

    #[derive(Copy, Default, Eq)]
    pub struct Score {
        /// Lines one card short of a winning line.
        pub lines: u16,
        /// Their total value.
        pub points: u16,
    }

    pub struct Round {
        /// `None` when a blocked round ended in a tie.
        pub winner: Option<u8>,
        pub reason: Reason,
        /// The winning line, or every short line the winner of a blocked round scored with.
        pub line: Vec<u16>,
        /// The winner's highest card from `line`, out of play for the rest of the game.
        pub trophy: Option<Card>,
        /// Per player, for blocked rounds; empty otherwise.
        pub scores: Vec<Score>,
    }

    pub struct Game {
        /// The top card of each square of the `SIZE`×`SIZE` table.
        pub board: Vec<Option<Card>>,
        /// Cards covered during the current round.
        pub covered: Vec<Card>,
        /// Each player's face-down deck; the first card is revealed and played next.
        pub decks: Vec<Vec<Card>>,
        pub turn: u8,
        /// Who opened the current round.
        pub starter: u8,
        pub rounds: Vec<Round>,
        pub winner: Option<u8>,
    }

    /// A move as the replay shows it.
    pub struct RecordedMove {
        pub player: u8,
        pub index: u16,
        pub card: Card,
        pub round: u16,
    }
}

impl Card {
    pub fn name(self) -> alloc::string::String {
        alloc::format!("{} {}", COLOR_NAMES[usize::from(self.color)], self.rank)
    }
}

/// Why a move was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Illegal {
    Finished,
    NoCard,
    Square,
}

impl Illegal {
    pub fn message(self) -> &'static str {
        match self {
            Illegal::Finished => "The game is over.",
            Illegal::NoCard => "You have no card to play.",
            Illegal::Square => "Your card cannot go there.",
        }
    }
}

/// The colors a player owns.
pub fn colors_of(players: usize, player: usize) -> Vec<u8> {
    let player = player as u8;
    if players == 2 {
        vec![player, player + 2]
    } else {
        vec![player]
    }
}

/// The player who owns a color, or `None` for the neutral color.
pub fn owner_of(players: usize, color: u8) -> Option<usize> {
    let color = usize::from(color);
    match players {
        2 => Some(color % 2),
        _ => (color < players).then_some(color),
    }
}

/// Cards in a winning line.
pub fn line_length(players: usize) -> usize {
    if players == 2 { 5 } else { 4 }
}

pub fn round_wins(rounds: &[Round], player: usize) -> usize {
    rounds
        .iter()
        .filter(|round| round.winner.map(usize::from) == Some(player))
        .count()
}

/// A rectangle of the table, in columns and rows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Area {
    pub left: usize,
    pub right: usize,
    pub top: usize,
    pub bottom: usize,
}

impl Area {
    fn at(index: usize) -> Area {
        let (x, y) = (index % SIZE, index / SIZE);
        Area {
            left: x,
            right: x,
            top: y,
            bottom: y,
        }
    }

    fn including(self, index: usize) -> Area {
        let cell = Area::at(index);
        Area {
            left: self.left.min(cell.left),
            right: self.right.max(cell.right),
            top: self.top.min(cell.top),
            bottom: self.bottom.max(cell.bottom),
        }
    }

    pub fn width(self) -> usize {
        self.right - self.left + 1
    }

    pub fn height(self) -> usize {
        self.bottom - self.top + 1
    }

    /// Table indices inside the area, row by row.
    pub fn cells(self) -> impl Iterator<Item = usize> {
        (self.top..=self.bottom)
            .flat_map(move |y| (self.left..=self.right).map(move |x| y * SIZE + x))
    }
}

/// The smallest area holding every card, or `None` for an empty table.
pub fn bounds(board: &[Option<Card>]) -> Option<Area> {
    board
        .iter()
        .enumerate()
        .filter(|(_, card)| card.is_some())
        .fold(None, |area, (index, _)| {
            Some(area.map_or(Area::at(index), |area: Area| area.including(index)))
        })
}

/// What the board shows: the layout, plus a ring of squares it may still grow into.
pub fn visible_area(board: &[Option<Card>], expand: bool) -> Area {
    let Some(area) = bounds(board) else {
        return Area::at(CENTER);
    };
    let across = usize::from(expand && area.width() < LIMIT);
    let down = usize::from(expand && area.height() < LIMIT);
    Area {
        left: area.left - across,
        right: area.right + across,
        top: area.top - down,
        bottom: area.bottom + down,
    }
}

/// The square `n` steps from `index` in direction `(dy, dx)`, if on the table.
fn step(index: usize, (dy, dx): (isize, isize), n: isize) -> Option<usize> {
    let x = (index % SIZE) as isize + dx * n;
    let y = (index / SIZE) as isize + dy * n;
    let on = |v: isize| (0..SIZE as isize).contains(&v);
    (on(x) && on(y)).then(|| y as usize * SIZE + x as usize)
}

/// `length` squares from `start` in a direction, if they are all on the table.
fn segment(start: usize, direction: (isize, isize), length: usize) -> Option<Vec<usize>> {
    (0..length as isize)
        .map(|n| step(start, direction, n))
        .collect()
}

/// Whether a card of value `rank` may go on square `index`. `area` is the
/// board's [`bounds`], passed in so callers checking many squares compute it once.
pub fn can_place(board: &[Option<Card>], area: Option<Area>, index: usize, rank: u8) -> bool {
    let Some(square) = board.get(index) else {
        return false;
    };
    if let Some(top) = square {
        return rank > top.rank;
    }
    let Some(area) = area else {
        return index == CENTER;
    };
    let grown = area.including(index);
    if grown.width() > LIMIT || grown.height() > LIMIT {
        return false;
    }
    // The four directions both ways reach all eight neighbors.
    DIRECTIONS.iter().any(|&direction| {
        [-1, 1]
            .into_iter()
            .any(|n| step(index, direction, n).is_some_and(|other| board[other].is_some()))
    })
}

/// Every square a card of value `rank` may go on.
pub fn targets(board: &[Option<Card>], rank: u8) -> Vec<usize> {
    let area = bounds(board);
    (0..board.len())
        .filter(|&index| can_place(board, area, index, rank))
        .collect()
}

/// The longest same-color run through `index`, if it is at least `length` long.
fn line_through(board: &[Option<Card>], index: usize, length: usize) -> Option<Vec<usize>> {
    let color = board[index]?.color;
    let same = |square: Option<usize>| {
        square
            .and_then(|square| board[square])
            .is_some_and(|card| card.color == color)
    };
    DIRECTIONS
        .iter()
        .map(|&direction| {
            let reach = |sign: isize| {
                (1..)
                    .take_while(|&n| same(step(index, direction, sign * n)))
                    .count() as isize
            };
            let (back, forward) = (reach(-1), reach(1));
            (-back..=forward)
                .filter_map(|n| step(index, direction, n))
                .collect::<Vec<_>>()
        })
        .filter(|line| line.len() >= length)
        .max_by_key(Vec::len)
}

/// Fisher–Yates, drawing from `random(n)`, uniform in `0..n`.
fn shuffle<T>(items: &mut [T], random: &mut impl FnMut(usize) -> usize) {
    for index in (1..items.len()).rev() {
        items.swap(index, random(index + 1));
    }
}

fn suit(color: u8) -> impl Iterator<Item = Card> {
    (0..18).map(move |index| Card {
        color,
        rank: index % 9 + 1,
    })
}

impl Game {
    pub fn new(players: usize, random: &mut impl FnMut(usize) -> usize) -> Game {
        let mut neutral: Vec<Card> = suit(NEUTRAL).collect();
        shuffle(&mut neutral, random);
        let decks = (0..players)
            .map(|player| {
                let mut deck: Vec<Card> = colors_of(players, player)
                    .into_iter()
                    .flat_map(suit)
                    .collect();
                if players == 3 {
                    deck.extend_from_slice(
                        &neutral[player * NEUTRAL_PER_PLAYER..][..NEUTRAL_PER_PLAYER],
                    );
                }
                shuffle(&mut deck, random);
                deck
            })
            .collect();
        Game {
            board: vec![None; SIZE * SIZE],
            covered: Vec::new(),
            decks,
            turn: 0,
            starter: 0,
            rounds: Vec::new(),
            winner: None,
        }
    }

    pub fn players(&self) -> usize {
        self.decks.len()
    }

    /// The card the player to move reveals next.
    pub fn next_card(&self) -> Option<Card> {
        self.decks[usize::from(self.turn)].first().copied()
    }

    /// Play the current player's next card on square `index`. `random` is
    /// only drawn from when a round ends and decks are reshuffled.
    pub fn play(
        &mut self,
        index: usize,
        random: &mut impl FnMut(usize) -> usize,
    ) -> Result<(), Illegal> {
        if self.winner.is_some() {
            return Err(Illegal::Finished);
        }
        let card = self.next_card().ok_or(Illegal::NoCard)?;
        if !can_place(&self.board, bounds(&self.board), index, card.rank) {
            return Err(Illegal::Square);
        }
        self.decks[usize::from(self.turn)].remove(0);
        if let Some(covered) = self.board[index].replace(card) {
            self.covered.push(covered);
        }
        let players = self.players();
        if let Some(owner) = owner_of(players, card.color)
            && let Some(line) = line_through(&self.board, index, line_length(players))
        {
            let round = Round {
                winner: Some(owner as u8),
                reason: Reason::Line,
                line: line.into_iter().map(|square| square as u16).collect(),
                trophy: None,
                scores: Vec::new(),
            };
            self.end_round(round, random);
            return Ok(());
        }
        let next = (usize::from(self.turn) + 1) % players;
        let can_move = self.decks[next]
            .first()
            .is_some_and(|card| !targets(&self.board, card.rank).is_empty());
        if can_move {
            self.turn = next as u8;
        } else {
            let round = self.blocked_round();
            self.end_round(round, random);
        }
        Ok(())
    }

    /// A blocked round goes to the most lines one card short of winning, then
    /// to the lowest total; a tie after that has no winner.
    fn blocked_round(&self) -> Round {
        let players = self.players();
        let length = line_length(players) - 1;
        let mut scores = vec![Score::default(); players];
        let mut cells = vec![BTreeSet::new(); players];
        for (start, card) in self
            .board
            .iter()
            .enumerate()
            .filter_map(|(index, card)| Some((index, (*card)?)))
        {
            let Some(owner) = owner_of(players, card.color) else {
                continue;
            };
            for direction in DIRECTIONS {
                let Some(line) = segment(start, direction, length) else {
                    continue;
                };
                let cards: Option<Vec<Card>> = line
                    .iter()
                    .map(|&square| self.board[square].filter(|other| other.color == card.color))
                    .collect();
                let Some(cards) = cards else { continue };
                scores[owner].lines += 1;
                scores[owner].points += cards.iter().map(|card| u16::from(card.rank)).sum::<u16>();
                cells[owner].extend(line);
            }
        }
        // `Less` when `a` is ahead of `b`.
        let ahead = |a: &Score, b: &Score| b.lines.cmp(&a.lines).then(a.points.cmp(&b.points));
        let mut order: Vec<usize> = (0..players).collect();
        order.sort_by(|&a, &b| ahead(&scores[a], &scores[b]));
        let (first, second) = (order[0], order[1]);
        let winner = (scores[first].lines > 0 && ahead(&scores[first], &scores[second]).is_lt())
            .then_some(first);
        Round {
            winner: winner.map(|player| player as u8),
            reason: Reason::Blocked,
            line: winner.map_or_else(Vec::new, |player| {
                cells[player].iter().map(|&square| square as u16).collect()
            }),
            trophy: None,
            scores,
        }
    }

    /// Record the round, then either end the game or return every card except
    /// the winner's trophy to its owner and start the next round.
    fn end_round(&mut self, mut round: Round, random: &mut impl FnMut(usize) -> usize) {
        let trophy_square = round.winner.and_then(|_| {
            round
                .line
                .iter()
                .map(|&square| usize::from(square))
                .max_by_key(|&square| self.board[square].map(|card| card.rank))
        });
        round.trophy = trophy_square.and_then(|square| self.board[square]);
        let winner = round.winner;
        self.rounds.push(round);
        if let Some(winner) = winner
            && round_wins(&self.rounds, usize::from(winner)) >= ROUNDS_TO_WIN
        {
            self.winner = Some(winner);
            return;
        }

        let players = self.players();
        let mut neutral = Vec::new();
        let on_table = self
            .board
            .iter_mut()
            .enumerate()
            .filter_map(|(square, top)| top.take().filter(|_| Some(square) != trophy_square));
        for card in core::mem::take(&mut self.covered)
            .into_iter()
            .chain(on_table.collect::<Vec<_>>())
        {
            match owner_of(players, card.color) {
                Some(owner) => self.decks[owner].push(card),
                None => neutral.push(card),
            }
        }
        // Played neutral cards are shared out equally; any remainder leaves the game.
        let share = neutral.len() / players;
        for (player, deck) in self.decks.iter_mut().enumerate() {
            deck.extend_from_slice(&neutral[player * share..][..share]);
            shuffle(deck, random);
        }
        self.starter = winner.unwrap_or(self.starter);
        self.turn = self.starter;
    }
}

/// The board after the first `count` recorded moves, within that move's round.
pub fn board_after(moves: &[RecordedMove], count: usize) -> Vec<Option<Card>> {
    let mut board = vec![None; SIZE * SIZE];
    if let Some(last) = count.checked_sub(1).and_then(|index| moves.get(index)) {
        for played in moves[..count]
            .iter()
            .filter(|played| played.round == last.round)
        {
            board[usize::from(played.index)] = Some(played.card);
        }
    }
    board
}
