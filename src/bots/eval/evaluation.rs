use std::ops::Add;

use crate::{
    board::Board,
    bots::eval::{pawns::Pawns, pesto::PeSTO},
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
}

impl Evaluation {
    pub fn calculate_score(&self, board: &Board) -> i32 {
        let (pesto_score, game_phase) = self.pesto.calculate_score(board);
        let pawns_score = self.pawns.calculate_score(board);

        (pesto_score + pawns_score).total_score(game_phase)
    }
}

impl Default for Evaluation {
    fn default() -> Self {
        Self {
            pesto: PeSTO::default(),
            pawns: Pawns::default(),
        }
    }
}
