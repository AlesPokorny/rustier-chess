use crate::{
    board::Board,
    bots::eval::evaluation::Score,
    types::{
        bitboard::BitBoard,
        piece::{Color, Pieces},
        square::Square,
    },
};

static PASSED_PAWN_MG: [i32; 8] = [0, 2, 3, 5, 10, 15, 25, 0];
static PASSED_PAWN_EG: [i32; 8] = [0, 3, 7, 13, 22, 33, 50, 0];

pub struct Pawns {
    passed_pawn_masks: [[BitBoard; 64]; 2],
    file_mask: [[BitBoard; 64]; 2],
}

impl Default for Pawns {
    fn default() -> Self {
        let mut passed_pawn_masks = [[BitBoard::zeros(); 64]; 2];
        let mut file_mask = [[BitBoard::zeros(); 64]; 2];

        for square_i in 0..64 {
            let square = Square::new(square_i);
            let square_rank = square.get_rank();
            let square_file = square.get_file();

            if [0, 7].contains(&square_rank) {
                continue;
            }

            for i in [-1, 0, 1] {
                if !(0..8).contains(&((square_file as i8) + i)) {
                    continue;
                }
                let new_file = ((square_file as i8) + i) as u8;
                for rank_i in square_rank + 1..8 {
                    let new_square = Square::new(rank_i * 8 + new_file);
                    passed_pawn_masks[Color::WHITE][square_i as usize].set_one(&new_square);
                    if i == 0 {
                        file_mask[Color::WHITE][square_i as usize].set_one(&new_square);
                    }
                }
                for rank_i in 1..square_rank {
                    let new_square = Square::new(rank_i * 8 + new_file);
                    passed_pawn_masks[Color::BLACK][square_i as usize].set_one(&new_square);
                    if i == 0 {
                        file_mask[Color::BLACK][square_i as usize].set_one(&new_square);
                    }
                }
            }
        }

        Self {
            passed_pawn_masks,
            file_mask,
        }
    }
}

impl Pawns {
    pub fn calculate_score(&self, board: &Board) -> Score {
        let mut mg: [i32; 2] = [0; 2];
        let mut eg: [i32; 2] = [0; 2];
        for color in [Color::WHITE, Color::BLACK] {
            let enemy_pawns = board.pieces[color ^ 1][Pieces::PAWN];
            let my_pawns = board.pieces[color][Pieces::PAWN];

            for pawn_square in my_pawns.get_ones() {
                if (self.passed_pawn_masks[color][pawn_square.as_usize()] & enemy_pawns).is_empty()
                {
                    let pawn_file = pawn_square.get_file();
                    let relative_rank = if color == Color::WHITE {
                        pawn_square.get_rank() as usize
                    } else {
                        7 - pawn_square.get_rank() as usize
                    };

                    let blocking_rank = if color == Color::WHITE {
                        pawn_square.get_rank() + 1
                    } else {
                        pawn_square.get_rank() - 1
                    };

                    if !(board.pieces[color][Pieces::PAWN]
                        & self.file_mask[color][pawn_square.as_usize()])
                    .is_empty()
                    {
                        continue;
                    }

                    let my_king_square = board.pieces[color][Pieces::KING].get_one();
                    let enemy_king_square = board.pieces[color ^ 1][Pieces::KING].get_one();

                    let my_king_distance = my_king_square
                        .get_file()
                        .abs_diff(pawn_file)
                        .max(my_king_square.get_rank().abs_diff(blocking_rank))
                        as i32;
                    let enemy_king_distance = enemy_king_square
                        .get_file()
                        .abs_diff(pawn_file)
                        .max(enemy_king_square.get_rank().abs_diff(blocking_rank))
                        as i32;

                    let king_distance_score = enemy_king_distance * 5 - my_king_distance * 2;
                    let king_rank_weight = (relative_rank as i32 - 2).max(0);

                    mg[color] += PASSED_PAWN_MG[relative_rank];
                    eg[color] +=
                        PASSED_PAWN_EG[relative_rank] + king_distance_score * king_rank_weight;
                }
            }
        }
        let mg_score = mg[board.state.turn] - mg[board.state.opponent];
        let eg_score = eg[board.state.turn] - eg[board.state.opponent];
        Score::new(mg_score, eg_score)
    }
}

#[cfg(test)]
mod test_pawns {
    use super::*;
    use crate::utils::zobrist::ZobristHasher;

    fn assert_passed_score(fen: &str, mg: i32, eg: i32) {
        let board = Board::from_fen(fen, &ZobristHasher::load()).unwrap();
        let pawns = Pawns::default();

        assert_eq!(
            pawns.calculate_score(&board).total_score(24),
            mg,
            "mg of {fen}"
        );
        assert_eq!(
            pawns.calculate_score(&board).total_score(0),
            eg,
            "eg of {fen}"
        );
    }

    #[test]
    fn free_pawn_gets_the_bonus_of_its_relative_rank() {
        let (mg, eg) = (PASSED_PAWN_MG[4], PASSED_PAWN_EG[4]);

        assert_passed_score("4k3/8/8/4P3/8/8/8/4K3 w - - 0 1", mg, eg);
        assert_passed_score("4k3/8/8/8/4p3/8/8/4K3 b - - 0 1", mg, eg);
        assert_passed_score("4k3/8/8/8/4p3/8/8/4K3 w - - 0 1", -mg, -eg);
    }

    #[test]
    fn enemy_pawn_ahead_stops_a_pawn_from_being_passed() {
        assert_passed_score("4k3/4p3/8/4P3/8/8/8/4K3 w - - 0 1", 0, 0);
        assert_passed_score("4k3/3p4/8/4P3/8/8/8/4K3 w - - 0 1", 0, 0);
        assert_passed_score("4k3/5p2/8/4P3/8/8/8/4K3 w - - 0 1", 0, 0);
    }

    #[test]
    fn enemy_pawn_beside_or_far_away_does_not_stop_a_passed_pawn() {
        assert_passed_score(
            "4k3/8/8/3pP3/8/8/8/4K3 w - - 0 1",
            PASSED_PAWN_MG[4] - PASSED_PAWN_MG[3],
            PASSED_PAWN_EG[4] - PASSED_PAWN_EG[3] - 7,
        );
        assert_passed_score(
            "4k3/6p1/8/4P3/8/8/8/4K3 w - - 0 1",
            PASSED_PAWN_MG[4] - PASSED_PAWN_MG[1],
            PASSED_PAWN_EG[4] - PASSED_PAWN_EG[1],
        );
        assert_passed_score(
            "4k3/8/7p/P7/8/8/8/4K3 w - - 0 1",
            PASSED_PAWN_MG[4] - PASSED_PAWN_MG[2],
            PASSED_PAWN_EG[4] - PASSED_PAWN_EG[2] + 20,
        );
    }
}
