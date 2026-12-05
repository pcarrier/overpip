//! Plays thousands of random games and checks the rules' invariants.

use overpip_core::rules::{
    Game, ROUNDS_TO_WIN, Reason, line_length, owner_of, round_wins, targets,
};

/// A small deterministic generator (SplitMix64), so failures reproduce.
struct Random(u64);

impl Random {
    fn below(&mut self, n: usize) -> usize {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((z ^ (z >> 31)) % n as u64) as usize
    }
}

fn owned_cards(players: usize) -> usize {
    if players == 2 { 36 } else { 18 }
}

#[test]
fn random_games_keep_every_invariant() {
    let mut random = Random(7);
    for players in [2, 3, 4] {
        for _ in 0..1500 {
            let mut game = Game::new(players, &mut |n| random.below(n));
            for (player, deck) in game.decks.iter().enumerate() {
                let own = deck
                    .iter()
                    .filter(|card| owner_of(players, card.color) == Some(player))
                    .count();
                assert_eq!(own, owned_cards(players));
                assert_eq!(deck.len() - own, if players == 3 { 6 } else { 0 });
            }
            let mut moves = 0;
            while game.winner.is_none() {
                let card = game.next_card().expect("the player to move holds a card");
                let options = targets(&game.board, card.rank);
                assert!(!options.is_empty(), "the player to move can always play");
                let index = options[random.below(options.len())];
                let before = game.rounds.len();
                let mut board = game.board.clone();
                board[index] = Some(card);
                game.play(index, &mut |n| random.below(n))
                    .expect("a listed target is legal");

                if game.rounds.len() > before {
                    let round = game.rounds.last().unwrap();
                    let line: Vec<usize> = round
                        .line
                        .iter()
                        .map(|&square| usize::from(square))
                        .collect();
                    if round.reason == Reason::Line {
                        let color = board[line[0]].unwrap().color;
                        assert!(line.len() >= line_length(players));
                        assert!(
                            line.iter()
                                .all(|&square| board[square].unwrap().color == color)
                        );
                        assert_eq!(owner_of(players, color), round.winner.map(usize::from));
                    }
                    if round.winner.is_some() {
                        let highest = line.iter().map(|&square| board[square].unwrap().rank).max();
                        assert_eq!(round.trophy.map(|card| card.rank), highest);
                    }
                    if game.winner.is_none() {
                        assert!(game.board.iter().all(Option::is_none) && game.covered.is_empty());
                        assert_eq!(game.turn, game.starter);
                        for (player, deck) in game.decks.iter().enumerate() {
                            let own = deck
                                .iter()
                                .filter(|card| owner_of(players, card.color) == Some(player))
                                .count();
                            let kept = game
                                .rounds
                                .iter()
                                .filter(|round| {
                                    round.winner.map(usize::from) == Some(player)
                                        && round.trophy.is_some()
                                })
                                .count();
                            assert_eq!(
                                own,
                                owned_cards(players) - kept,
                                "a player's own cards are all accounted for"
                            );
                        }
                    }
                }
                moves += 1;
                assert!(moves < 5000, "games end");
            }
            let winner = usize::from(game.winner.unwrap());
            assert_eq!(round_wins(&game.rounds, winner), ROUNDS_TO_WIN);
        }
    }
}

/// Alternate which seat the bot plays while preserving the deck seed.
#[test]
fn tactical_bot_beats_random_play_from_every_seat() {
    use overpip_core::bot::{Difficulty, choose_move};
    for players in [2, 3, 4] {
        let mut wins = vec![0; players];
        for seed in 0..8 {
            for (seat, wins) in wins.iter_mut().enumerate() {
                let mut deck = Random(seed);
                let mut bot = Random(31);
                let mut opponent = Random(43);
                let mut game = Game::new(players, &mut |n| deck.below(n));
                while game.winner.is_none() {
                    let card = game.next_card().unwrap();
                    let index = if usize::from(game.turn) == seat {
                        let off_board = game
                            .covered
                            .iter()
                            .copied()
                            .chain(game.rounds.iter().filter_map(|r| r.trophy));
                        let sizes: Vec<_> = game.decks.iter().map(Vec::len).collect();
                        choose_move(
                            &game.board,
                            card,
                            off_board,
                            seat,
                            &sizes,
                            Difficulty::Hard,
                            &mut |n| bot.below(n),
                        )
                        .unwrap()
                    } else {
                        let legal = targets(&game.board, card.rank);
                        legal[opponent.below(legal.len())]
                    };
                    game.play(index, &mut |n| deck.below(n)).unwrap();
                }
                *wins += usize::from(game.winner == Some(seat as u8));
            }
        }
        assert!(
            wins.iter().all(|&w| w >= 6),
            "{players} players, wins by seat: {wins:?}"
        );
    }
}
