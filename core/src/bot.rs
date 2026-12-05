//! A tactical opponent for two-player games. Its only inputs are observable cards.

use crate::rules::{
    Area, Card, DIRECTIONS, LIMIT, SIZE, blocked_round, bounds, shuffle, step, targets,
};

const LENGTH: usize = 5;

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
type Score = (bool, i32, i32);

/// Choose a square for the revealed card. `off_board` contains the cards
/// covered this round and the trophies from previous rounds, each counted once.
pub fn duel_move(
    board: &[Option<Card>],
    card: Card,
    off_board: impl Iterator<Item = Card>,
    difficulty: Difficulty,
    random: &mut impl FnMut(usize) -> usize,
) -> Option<usize> {
    let legal = targets(board, card.rank);
    if legal.len() <= 1 {
        return legal.first().copied();
    }

    // draws[color][rank] is the number of unseen cards that can cover that rank.
    let mut draws = [[2i32; 10]; 4];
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

    let mut ranked = placements(board, card, &draws, &legal);
    // Stable sorting after a shuffle varies ties without favoring a corner.
    shuffle(&mut ranked, random);
    ranked.sort_by_key(|&(_, score)| core::cmp::Reverse(score));
    let best = ranked[0].1;
    if best.0 {
        return Some(ranked[0].0);
    }
    let safe = ranked.partition_point(|&(_, score)| score.1 == best.1);
    let pool = match difficulty {
        Difficulty::Beginner => ranked.len().div_ceil(2),
        Difficulty::Easy => ranked.len().div_ceil(4),
        Difficulty::Medium => safe.div_ceil(6),
        // Hard usually takes its first choice, with some variety among the
        // strongest moves that leave the same immediate risk.
        Difficulty::Hard if random(4) == 0 => safe.min(3),
        Difficulty::Hard => 1,
        Difficulty::Expert => {
            let candidates = &ranked[..safe.min(4)];
            return Some(look_ahead(board, card, &draws, candidates, random));
        }
    };
    Some(ranked[random(pool)].0)
}

fn placements(
    board: &[Option<Card>],
    card: Card,
    draws: &Draws,
    legal: &[usize],
) -> Vec<(usize, Score)> {
    let area = bounds(board).expect("only the forced opening has an empty board");
    let windows = windows(area);
    let occupied = board.iter().flatten().count();
    let mut after = board.to_vec();
    legal
        .iter()
        .map(|&index| {
            let old = after[index].replace(card);
            let full = occupied + usize::from(old.is_none()) == LIMIT * LIMIT;
            let score = evaluate(&after, index, &windows, draws, full);
            after[index] = old;
            (index, score)
        })
        .collect()
}

/// Compare the leading placements against the same sample of possible replies.
/// Each simulated opponent chooses its best tactical move for the card drawn.
fn look_ahead(
    board: &[Option<Card>],
    card: Card,
    draws: &Draws,
    candidates: &[(usize, Score)],
    random: &mut impl FnMut(usize) -> usize,
) -> usize {
    let first = candidates[0].0;
    if candidates.len() == 1 {
        return first;
    }
    let other = 1 - usize::from(card.color) % 2;
    let mut replies = Vec::new();
    for color in [other, other + 2] {
        for rank in 1..=9 {
            let copies = draws[color][rank - 1] - draws[color][rank];
            for _ in 0..copies {
                replies.push(Card {
                    color: color as u8,
                    rank: rank as u8,
                });
            }
        }
    }
    if replies.is_empty() {
        return first;
    }
    shuffle(&mut replies, random);
    replies.truncate(4);
    let mut after = board.to_vec();
    let mut choice = first;
    let mut least = None;
    for &(square, _) in candidates {
        let old = after[square].replace(card);
        let mut cost = (0, 0, 0);
        for &reply in &replies {
            let legal = targets(&after, reply.rank);
            if legal.is_empty() {
                if let Some(winner) = blocked_round(&after, 2).winner {
                    cost.0 += if usize::from(winner) == other { 1 } else { -1 };
                }
            } else {
                let mut next = *draws;
                for n in &mut next[usize::from(reply.color)][..usize::from(reply.rank)] {
                    *n -= 1;
                }
                let (_, (win, decisive, position)) = placements(&after, reply, &next, &legal)
                    .into_iter()
                    .max_by_key(|&(_, score)| score)
                    .unwrap();
                cost.0 += i32::from(win);
                cost.1 += decisive;
                cost.2 += position;
            }
        }
        after[square] = old;
        if least.is_none_or(|least| cost < least) {
            least = Some(cost);
            choice = square;
        }
    }
    choice
}

struct Window {
    cells: [usize; LENGTH],
    /// Bounds including the existing layout and both ends of this line.
    area: Area,
}

fn fits(area: Area) -> bool {
    area.width() <= LIMIT && area.height() <= LIMIT
}

fn windows(area: Area) -> Vec<Window> {
    let mut windows = Vec::new();
    for start in 0..SIZE * SIZE {
        for direction in DIRECTIONS {
            let Some(end) = step(start, direction, LENGTH as isize - 1) else {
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

/// Prefer winning now, then the balance of draws that immediately decide the
/// round, then the strength and number of lines each player could still build.
fn evaluate(
    board: &[Option<Card>],
    played: usize,
    windows: &[Window],
    draws: &Draws,
    full: bool,
) -> Score {
    let seat = usize::from(board[played].unwrap().color) % 2;
    let mut position = [0; 2];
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
            if aligned == LENGTH {
                return (true, 0, 0);
            }
            if aligned == 0 {
                continue;
            }
            // A gap can be empty or contain a card of either player's other colors.
            let barrier = cards
                .iter()
                .flatten()
                .filter(|c| usize::from(c.color) != color)
                .map(|c| c.rank)
                .max()
                .unwrap_or(0);
            let outs = draws[color][usize::from(barrier)];
            if aligned == LENGTH - 1 {
                // The same draw may win in several places. Count it only once.
                win_draws[color] = win_draws[color].max(outs);
            }
            const VALUE: [i32; LENGTH] = [0, 1, 6, 36, 216];
            position[color % 2] += VALUE[aligned] * outs * (6 + strength[color] / aligned as i32);
        }
    }

    let other = 1 - seat;
    let mut decisive = -win_draws[other] - win_draws[other + 2];
    let remaining = draws[other][0] + draws[other + 2][0];
    let blocked = if remaining == 0 {
        1 // The opponent has exhausted their deck.
    } else if full {
        let lowest = board
            .iter()
            .flatten()
            .map(|card| usize::from(card.rank))
            .min()
            .unwrap();
        remaining - draws[other][lowest] - draws[other + 2][lowest]
    } else {
        0
    };
    if blocked > 0 {
        match blocked_round(board, 2).winner {
            Some(winner) if usize::from(winner) == seat => decisive += blocked,
            Some(_) => decisive -= blocked,
            None => {}
        }
    }
    (false, decisive, position[seat] - position[other])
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
        let windows = windows(bounds(&board).unwrap());
        let mut draws = [[0; 10]; 4];
        draws[0][0] = 4;
        draws[0][8] = 1;
        let played = CENTER + 3 + SIZE;
        assert_eq!(evaluate(&board, played, &windows, &draws, false).1, -1);
        draws[0][8] = 0;
        assert_eq!(evaluate(&board, played, &windows, &draws, false).1, 0);
    }
}
