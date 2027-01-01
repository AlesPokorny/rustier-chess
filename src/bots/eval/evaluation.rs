use std::ops::Add;

use crate::{
    board::Board,
    bots::eval::{
        attacks::Attacks, king_safety::KingSafety, mobility::calculate_mobility_score,
        pawns::Pawns, pesto::PeSTO,
    },
    moves::move_mask_gen::MoveGenMasks,
};

#[derive(Default)]
pub struct Score {
    mg: i32,
    eg: i32,
}

impl Score {
    pub fn new(mg: i32, eg: i32) -> Self {
        Self { mg, eg }
    }

    pub fn total_score(&self, game_phase: i32) -> i32 {
        let mg_phase = game_phase.min(24);
        let eg_phase = 24 - mg_phase;
        (self.mg * mg_phase + self.eg * eg_phase) / 24
    }

    pub fn from_mg_eg_arrays(mg: [i32; 2], eg: [i32; 2], turn: usize) -> Self {
        Self {
            mg: mg[turn] - mg[turn ^ 1],
            eg: eg[turn] - eg[turn ^ 1],
        }
    }
}

impl Add for Score {
    type Output = Self;

    fn add(self, rhs: Self) -> Self::Output {
        Self {
            mg: self.mg + rhs.mg,
            eg: self.eg + rhs.eg,
        }
    }
}

pub struct Evaluation {
    pesto: PeSTO,
    pawns: Pawns,
    king_safety: KingSafety,
}

impl Evaluation {
    pub fn calculate_score(&self, board: &Board, move_gen_masks: &MoveGenMasks) -> i32 {
        let (pesto_score, game_phase) = self.pesto.calculate_score(board);
        let pawns_score = self.pawns.calculate_score(board);
        let attacks = Attacks::new(board, move_gen_masks);
        let mobility_score = calculate_mobility_score(board, move_gen_masks, &attacks);
        let king_safety = self.king_safety.calculate_score(board, &attacks);

        (pesto_score + pawns_score + mobility_score + king_safety).total_score(game_phase)
    }
}

impl Evaluation {
    pub fn new(move_gen_masks: &MoveGenMasks) -> Self {
        Self {
            pesto: PeSTO::default(),
            pawns: Pawns::default(),
            king_safety: KingSafety::new(move_gen_masks),
        }
    }
}

#[cfg(test)]
mod test_evaluation {
    use super::*;
    use crate::utils::zobrist::ZobristHasher;

    fn swap_colors(text: &str) -> String {
        text.chars()
            .map(|c| {
                if c.is_ascii_uppercase() {
                    c.to_ascii_lowercase()
                } else {
                    c.to_ascii_uppercase()
                }
            })
            .collect()
    }

    fn mirror(fen: &str) -> String {
        let parts: Vec<&str> = fen.split(' ').collect();
        let ranks: Vec<String> = parts[0].split('/').rev().map(swap_colors).collect();
        let turn = if parts[1] == "w" { "b" } else { "w" };
        let castling = swap_colors(parts[2]);
        let en_passant = parts[3]
            .replace('3', "x")
            .replace('6', "3")
            .replace('x', "6");

        format!(
            "{} {turn} {castling} {en_passant} {} {}",
            ranks.join("/"),
            parts[4],
            parts[5]
        )
    }

    fn evaluate(fen: &str) -> i32 {
        let move_gen_mask = MoveGenMasks::load();
        let board = Board::from_fen(fen, &ZobristHasher::load()).unwrap();
        Evaluation::new(&move_gen_mask).calculate_score(&board, &move_gen_mask)
    }

    #[test]
    fn mirrored_positions_score_the_same_for_the_side_to_move() {
        let fens = [
            "r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/2N2Q1p/PPPBBPPP/R3K2R w KQkq - 0 1",
            "8/2p5/3p4/KP5r/1R3p1k/8/4P1P1/8 w - - 0 1",
            "r4rk1/1pp1qppp/p1np1n2/2b1p1B1/2B1P1b1/P1NP1N2/1PP1QPPP/R4RK1 w - - 0 10",
            "4k3/1P6/8/3pP3/6p1/8/P6P/4K3 w - d6 0 1",
        ];

        for fen in fens {
            assert_eq!(evaluate(fen), evaluate(&mirror(fen)), "asymmetry in {fen}");
        }
    }

    #[test]
    fn starting_position_is_balanced() {
        assert_eq!(
            evaluate("rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1"),
            0
        );
    }

    #[test]
    fn score_is_tapered_by_game_phase() {
        let score = Score::new(100, 40);

        assert_eq!(score.total_score(24), 100);
        assert_eq!(score.total_score(12), 70);
        assert_eq!(score.total_score(0), 40);
        assert_eq!(score.total_score(30), 100);
    }
}
