//! A tactical opponent for local games. Its only inputs are observable cards.

use crate::rules::{
    Area, Card, DIRECTIONS, LIMIT, NEUTRAL, SIZE, blocked_round, bounds, line_length, owner_of,
    shuffle, step, targets,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Difficulty {
    #[default]
    Beginner,
    Easy,
    Medium,
    Hard,
    Expert,
}

type Draws = [[i32; 10]; 4];
type Score = (i32, i32, i32);

#[derive(Clone, Copy)]
struct Turn {
    players: usize,
    seat: usize,
}

impl Turn {
    fn next(self) -> Self {
        Self {
            seat: (self.seat + 1) % self.players,
            ..self
        }
    }
}

#[derive(Clone)]
struct Stock {
    /// Number of unseen cards of each color strictly above each rank.
    draws: Draws,
    /// Public deck sizes reveal how many neutral cards remain in each seat,
    /// but their ranks and the ranks of previous neutral discards can be unknown.
    neutral: [i32; 4],
}

impl Stock {
    fn new(board: &[Option<Card>], card: Card, off_board: impl Iterator<Item = Card>) -> Self {
        let mut draws = [[2; 10]; 4];
        for seen in board
            .iter()
            .flatten()
            .copied()
            .chain(off_board)
            .chain([card])
        {
            draws[usize::from(seen.color)][usize::from(seen.rank)] -= 1;
        }
        for ranks in &mut draws {
            let mut higher = 0;
            for count in ranks.iter_mut().rev() {
                let copies = *count;
                *count = higher;
                higher += copies;
            }
        }
        Self {
            draws,
            neutral: [0; 4],
        }
    }

    fn remove(&mut self, turn: Turn, card: Card) {
        for n in &mut self.draws[usize::from(card.color)][..usize::from(card.rank)] {
            *n -= 1;
        }
        if owner_of(turn.players, card.color).is_none() {
            self.neutral[turn.seat] -= 1;
        }
    }

    fn sample_replies(&self, turn: Turn, random: &mut impl FnMut(usize) -> usize) -> Vec<Card> {
        let mut replies = Vec::new();
        let mut neutral = Vec::new();
        for (color, ranks) in self.draws.iter().enumerate() {
            let pile = match owner_of(turn.players, color as u8) {
                Some(seat) if seat == turn.seat => &mut replies,
                None if self.neutral[turn.seat] > 0 => &mut neutral,
                _ => continue,
            };
            for rank in 1..=9 {
                for _ in 0..(ranks[rank - 1] - ranks[rank]) {
                    pile.push(Card {
                        color: color as u8,
                        rank: rank as u8,
                    });
                }
            }
        }
        shuffle(&mut neutral, random);
        replies.extend(neutral.into_iter().take(self.neutral[turn.seat] as usize));
        shuffle(&mut replies, random);
        replies.truncate(4);
        replies
    }

    /// Expected blocked draws, in hundredths of a card. An empty deck is a
    /// certain block. A full board requires a draw higher than its lowest card.
    fn blocked_draws(&self, board: &[Option<Card>], turn: Turn, full: bool) -> i32 {
        let owned = self
            .draws
            .iter()
            .enumerate()
            .filter(|(color, _)| owner_of(turn.players, *color as u8) == Some(turn.seat))
            .map(|(_, ranks)| ranks);
        let neutral = self.neutral[turn.seat];
        if owned.clone().all(|ranks| ranks[0] == 0) && neutral == 0 {
            return 100;
        }
        if !full {
            return 0;
        }
        let low = board
            .iter()
            .flatten()
            .map(|card| usize::from(card.rank))
            .min()
            .unwrap();
        let mut blocked = owned.map(|ranks| ranks[0] - ranks[low]).sum::<i32>() * 100;
        if neutral > 0 {
            let ranks = &self.draws[usize::from(NEUTRAL)];
            blocked += 100 * neutral * (ranks[0] - ranks[low]) / ranks[0];
        }
        blocked
    }
}

/// Choose a square using the public board and deck sizes (before placing the
/// revealed card). Off-board cards are covers this round and earlier trophies.
pub fn choose_move(
    board: &[Option<Card>],
    card: Card,
    off_board: impl Iterator<Item = Card>,
    seat: usize,
    deck_sizes: &[usize],
    difficulty: Difficulty,
    random: &mut impl FnMut(usize) -> usize,
) -> Option<usize> {
    let turn = Turn {
        players: deck_sizes.len(),
        seat,
    };
    let mut stock = Stock::new(board, card, off_board);
    if turn.players == 3 {
        for (player, &size) in deck_sizes.iter().enumerate() {
            stock.neutral[player] =
                size as i32 - i32::from(player == seat) - stock.draws[player][0];
        }
    }
    if turn.players == 2 {
        ranked_move::<{ line_length(2) }>(board, card, turn, &stock, difficulty, random)
    } else {
        ranked_move::<{ line_length(3) }>(board, card, turn, &stock, difficulty, random)
    }
}

/// Two-player callers can infer both deck sizes from the seen cards alone.
pub fn duel_move(
    board: &[Option<Card>],
    card: Card,
    off_board: impl Iterator<Item = Card>,
    difficulty: Difficulty,
    random: &mut impl FnMut(usize) -> usize,
) -> Option<usize> {
    let turn = Turn {
        players: 2,
        seat: owner_of(2, card.color)?,
    };
    ranked_move::<{ line_length(2) }>(
        board,
        card,
        turn,
        &Stock::new(board, card, off_board),
        difficulty,
        random,
    )
}

fn ranked_move<const N: usize>(
    board: &[Option<Card>],
    card: Card,
    turn: Turn,
    stock: &Stock,
    difficulty: Difficulty,
    random: &mut impl FnMut(usize) -> usize,
) -> Option<usize> {
    let legal = targets(board, card.rank);
    if legal.len() <= 1 {
        return legal.first().copied();
    }
    let mut ranked: Vec<_> = placements::<N>(board, card, turn, stock, &legal)
        .into_iter()
        .map(|(index, scores)| (index, scores[turn.seat]))
        .collect();
    shuffle(&mut ranked, random);
    ranked.sort_by_key(|&(_, score)| core::cmp::Reverse(score));
    let best = ranked[0].1;
    if best.0 == 1 {
        return Some(ranked[0].0);
    }
    let safe = ranked.partition_point(|&(_, score)| score.1 == best.1);
    let pool = match difficulty {
        Difficulty::Beginner => ranked.len().div_ceil(2),
        Difficulty::Easy => ranked.len().div_ceil(4),
        Difficulty::Medium => safe.div_ceil(6),
        Difficulty::Hard if random(4) == 0 => safe.min(3),
        Difficulty::Hard => 1,
        Difficulty::Expert => {
            return Some(look_ahead::<N>(
                board,
                card,
                turn,
                stock,
                &ranked[..safe.min(4)],
                random,
            ));
        }
    };
    Some(ranked[random(pool)].0)
}

fn placements<const N: usize>(
    board: &[Option<Card>],
    card: Card,
    turn: Turn,
    stock: &Stock,
    legal: &[usize],
) -> Vec<(usize, [Score; 4])> {
    let area = bounds(board).expect("only the forced opening has an empty board");
    let windows = windows::<N>(area);
    let occupied = board.iter().flatten().count();
    let mut after = board.to_vec();
    legal
        .iter()
        .map(|&index| {
            let old = after[index].replace(card);
            let full = occupied + usize::from(old.is_none()) == LIMIT * LIMIT;
            let scores = evaluate(&after, index, &windows, turn, stock, full);
            after[index] = old;
            (index, scores)
        })
        .collect()
}

/// Each simulated opponent chooses its own best reply. Judge that board from
/// the original seat: in multiplayer a threat to a third player can help us.
fn look_ahead<const N: usize>(
    board: &[Option<Card>],
    card: Card,
    turn: Turn,
    stock: &Stock,
    candidates: &[(usize, Score)],
    random: &mut impl FnMut(usize) -> usize,
) -> usize {
    let first = candidates[0].0;
    let next = turn.next();
    if candidates.len() == 1 {
        return first;
    }
    let replies = stock.sample_replies(next, random);
    if replies.is_empty() {
        return first;
    }
    let mut after = board.to_vec();
    let mut choice = first;
    let mut best = None;
    for &(square, _) in candidates {
        let old = after[square].replace(card);
        let mut value = (0, 0, 0);
        for &reply in &replies {
            let legal = targets(&after, reply.rank);
            if legal.is_empty() {
                if let Some(winner) = blocked_round(&after, turn.players).winner {
                    value.0 += if usize::from(winner) == turn.seat {
                        1
                    } else {
                        -1
                    };
                }
            } else {
                let mut after_draw = stock.clone();
                after_draw.remove(next, reply);
                let (_, scores) = placements::<N>(&after, reply, next, &after_draw, &legal)
                    .into_iter()
                    .max_by_key(|(_, scores)| scores[next.seat])
                    .unwrap();
                let (win, decisive, position) = scores[turn.seat];
                value.0 += win;
                value.1 += decisive;
                value.2 += position;
            }
        }
        after[square] = old;
        if best.is_none_or(|best| value > best) {
            best = Some(value);
            choice = square;
        }
    }
    choice
}

struct Window<const N: usize> {
    cells: [usize; N],
    area: Area,
}

fn fits(area: Area) -> bool {
    area.width() <= LIMIT && area.height() <= LIMIT
}

fn windows<const N: usize>(area: Area) -> Vec<Window<N>> {
    let mut windows = Vec::new();
    for start in 0..SIZE * SIZE {
        for direction in DIRECTIONS {
            let Some(end) = step(start, direction, N as isize - 1) else {
                continue;
            };
            let area = area.including(start).including(end);
            if fits(area) {
                let cells = core::array::from_fn(|i| step(start, direction, i as isize).unwrap());
                windows.push(Window { cells, area });
            }
        }
    }
    windows
}

fn evaluate<const N: usize>(
    board: &[Option<Card>],
    played: usize,
    windows: &[Window<N>],
    turn: Turn,
    stock: &Stock,
    full: bool,
) -> [Score; 4] {
    let mut position = [0; 4];
    let mut win_draws = [0; 4];
    for window in windows {
        if !fits(window.area.including(played)) {
            continue;
        }
        let cards = window.cells.map(|i| board[i]);
        let mut count = [0usize; 4];
        let mut strength = [0; 4];
        for card in cards.iter().flatten() {
            let color = usize::from(card.color);
            count[color] += 1;
            strength[color] += i32::from(card.rank);
        }
        for (color, &aligned) in count.iter().enumerate() {
            if aligned == 0 {
                continue;
            }
            let Some(owner) = owner_of(turn.players, color as u8) else {
                continue;
            };
            if aligned == N {
                return core::array::from_fn(|seat| (if seat == owner { 1 } else { -1 }, 0, 0));
            }
            let barrier = cards
                .iter()
                .flatten()
                .filter(|c| usize::from(c.color) != color)
                .map(|c| c.rank)
                .max()
                .unwrap_or(0);
            let outs = stock.draws[color][usize::from(barrier)];
            if aligned == N - 1 {
                win_draws[color] = win_draws[color].max(outs);
            }
            const VALUE: [i32; 5] = [0, 1, 6, 36, 216];
            position[owner] += VALUE[aligned] * outs * (6 + strength[color] / aligned as i32);
        }
    }

    let next = turn.next();
    let threats = win_draws
        .iter()
        .enumerate()
        .filter(|(color, _)| owner_of(turn.players, *color as u8) == Some(next.seat))
        .map(|(_, wins)| wins)
        .sum::<i32>()
        * 100;
    let blocked = stock.blocked_draws(board, next, full);
    let blocked_winner = (blocked > 0)
        .then(|| blocked_round(board, turn.players).winner)
        .flatten();
    core::array::from_fn(|seat| {
        let mut decisive = if seat == next.seat { threats } else { -threats };
        if let Some(winner) = blocked_winner {
            decisive += if seat == usize::from(winner) {
                blocked
            } else {
                -blocked
            };
        }
        let rival = position[..turn.players]
            .iter()
            .enumerate()
            .filter(|(i, _)| *i != seat)
            .map(|(_, value)| *value)
            .max()
            .unwrap();
        (0, decisive, position[seat] - rival)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::CENTER;

    fn cards(positions: &[(usize, u8, u8)]) -> Vec<Option<Card>> {
        let mut board = vec![None; SIZE * SIZE];
        for &(index, color, rank) in positions {
            board[index] = Some(Card { color, rank });
        }
        board
    }

    #[test]
    fn every_level_takes_a_diagonal_win_by_covering() {
        let d = SIZE + 1;
        let board = cards(&[
            (CENTER - 2 * d, 2, 1),
            (CENTER - d, 2, 2),
            (CENTER, 1, 4),
            (CENTER + d, 2, 3),
            (CENTER + 2 * d, 2, 4),
        ]);
        for level in [
            Difficulty::Beginner,
            Difficulty::Easy,
            Difficulty::Medium,
            Difficulty::Hard,
            Difficulty::Expert,
        ] {
            assert_eq!(
                duel_move(
                    &board,
                    Card { color: 2, rank: 5 },
                    core::iter::empty(),
                    level,
                    &mut |_| 0
                ),
                Some(CENTER)
            );
        }
    }

    #[test]
    fn breaks_a_line_with_two_open_ends() {
        let board = cards(&[
            (CENTER - 1, 0, 9),
            (CENTER, 0, 8),
            (CENTER + 1, 0, 9),
            (CENTER + 2, 0, 8),
        ]);
        for level in [Difficulty::Medium, Difficulty::Hard, Difficulty::Expert] {
            let pick = duel_move(
                &board,
                Card { color: 3, rank: 9 },
                core::iter::empty(),
                level,
                &mut |_| 0,
            )
            .unwrap();
            assert!([CENTER, CENTER + 2].contains(&pick));
        }
    }

    #[test]
    fn neutral_card_breaks_next_players_line_instead_of_completing_a_neutral_line() {
        let board = cards(&[
            (CENTER - SIZE - 1, NEUTRAL, 1),
            (CENTER - SIZE, NEUTRAL, 2),
            (CENTER - SIZE + 1, NEUTRAL, 3),
            (CENTER - 1, 1, 9),
            (CENTER, 1, 4),
            (CENTER + 1, 1, 9),
        ]);
        for level in [Difficulty::Medium, Difficulty::Hard, Difficulty::Expert] {
            assert_eq!(
                choose_move(
                    &board,
                    Card {
                        color: NEUTRAL,
                        rank: 9
                    },
                    core::iter::empty(),
                    0,
                    &[23, 20, 23],
                    level,
                    &mut |_| 0
                ),
                Some(CENTER)
            );
        }
    }

    #[test]
    fn fourth_seat_wins_with_a_violet_line_of_four() {
        let board = cards(&[
            (CENTER - SIZE, 3, 1),
            (CENTER, 0, 5),
            (CENTER + SIZE, 3, 2),
            (CENTER + 2 * SIZE, 3, 3),
        ]);
        assert_eq!(
            choose_move(
                &board,
                Card { color: 3, rank: 6 },
                core::iter::empty(),
                3,
                &[17, 18, 18, 15],
                Difficulty::Beginner,
                &mut |_| 0
            ),
            Some(CENTER)
        );
    }

    #[test]
    fn only_counts_winning_replies_that_are_left_and_fit_the_layout() {
        // The layout is six columns wide. One end of the run falls outside it,
        // and the sole in-bounds completion would have to cover an eight.
        let board = cards(&[
            (CENTER - 2, 0, 1),
            (CENTER - 1, 0, 2),
            (CENTER, 0, 3),
            (CENTER + 1, 0, 4),
            (CENTER + 2, 1, 8),
            (CENTER + 3 + SIZE, 1, 3),
        ]);
        let windows = windows::<5>(bounds(&board).unwrap());
        let turn = Turn {
            seat: 1,
            players: 2,
        };
        let mut stock = Stock {
            draws: [[0; 10]; 4],
            neutral: [0; 4],
        };
        stock.draws[0][0] = 4;
        stock.draws[0][8] = 1;
        let played = CENTER + 3 + SIZE;
        assert_eq!(
            evaluate(&board, played, &windows, turn, &stock, false)[1].1,
            -100
        );
        stock.draws[0][8] = 0;
        assert_eq!(
            evaluate(&board, played, &windows, turn, &stock, false)[1].1,
            0
        );
    }
}
