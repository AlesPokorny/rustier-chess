use crate::{
    board::Board,
    types::{
        bitboard::BitBoard,
        piece::{Color, Pieces},
        square::Square,
        state::Castling,
    },
    utils::zobrist::ZobristHash,
};
use std::{
    fmt::{self, Display},
    hash::{Hash, Hasher},
};

#[derive(Clone, Copy)]
pub struct PolyglotMove(pub u16);

#[derive(Clone, Copy)]
/// bit 0..5     destination
/// bit 6..11    origin
/// bit 12..13   promotion piece (0 queen, 1 rook, 2 bishop, 3 knight)
/// bit 14..15   1 - promotion flag, 2 en passant, 3 castling
pub struct Move(pub u16);

pub struct UnmakeMoveHelper {
    pub origin: Square,
    pub destination: Square,
    pub move_bb: BitBoard,
    pub piece: usize,
    pub capture: Option<usize>,
    pub prev_en_passant: Option<Square>,
    pub prev_hash: ZobristHash,
    pub prev_halfmove: u8,
    pub prev_castling: Castling,
    pub special_move: u8,
}

pub struct UnmakeNullMoveHelper {
    pub prev_en_passant: Option<Square>,
    pub prev_hash: ZobristHash,
    pub prev_halfmove: u8,
}

impl Move {
    pub fn new() -> Self {
        Self(0)
    }

    pub fn from_origin_and_destination(destination: &Square, origin: &Square) -> Self {
        Self(destination.as_u16() | (origin.as_u16() << 6))
    }

    pub fn set_castling(&mut self) {
        self.0 |= 0xc000 // 3 << 14
    }

    pub fn set_promotion(&mut self, piece_type: usize) {
        let piece_value: u16 = match piece_type {
            (0..=3) => piece_type as u16,
            _ => panic!("Cannot promote to king nor pawn"),
        };
        self.0 |= piece_value << 12;
        self.0 |= 0x4000; // 1 << 14
    }

    pub fn set_en_passant(&mut self) {
        self.0 |= 0x8000; // 1 << 15
    }

    pub fn get_destination(&self) -> Square {
        Square::new((self.0 & 0x3f) as u8) // 0b111111
    }

    pub fn get_origin(&self) -> Square {
        Square::new(((self.0 & 0xfc0) >> 6) as u8) // 0b111111000000
    }

    ///1 - promotion flag, 2 en passant, 3 castling
    pub fn special_move(&self) -> u16 {
        self.0 >> 14
    }

    pub fn get_promotion_piece(&self) -> usize {
        ((self.0 & 0x3000) >> 12) as usize
    }
    pub fn parse(input: &str) -> Option<Self> {
        if !input.is_ascii() || !(4..=5).contains(&input.len()) {
            return None;
        }
        let origin = Square::parse(&input[0..2])?;
        let destination = Square::parse(&input[2..4])?;

        let mut output = Move::from_origin_and_destination(&destination, &origin);

        match input.as_bytes().get(4) {
            None => {}
            Some(b'q') => output.set_promotion(Pieces::QUEEN),
            Some(b'n') => output.set_promotion(Pieces::KNIGHT),
            Some(b'r') => output.set_promotion(Pieces::ROOK),
            Some(b'b') => output.set_promotion(Pieces::BISHOP),
            Some(_) => return None,
        }

        Some(output)
    }

    pub fn from_long_str(input: &str) -> Self {
        Self::parse(input).expect("invalid move")
    }

    pub fn to_long_string(self) -> String {
        let origin = self.get_origin();
        let destination = self.get_destination();
        let mut output = "".to_owned();
        output.push_str(&origin.to_string());
        output.push_str(&destination.to_string());

        if self.special_move() != 1 {
            return output;
        }

        let promotion_piece = match self.get_promotion_piece() {
            Pieces::QUEEN => "q",
            Pieces::KNIGHT => "n",
            Pieces::ROOK => "r",
            Pieces::BISHOP => "b",
            _ => panic!("Unexpected promotion piece {}", self.get_promotion_piece()),
        };
        output.push_str(promotion_piece);
        output
    }

    pub fn from_polyglot_move(polyglot_move: &PolyglotMove, board: &Board) -> Self {
        let origin = Square::new(((polyglot_move.0 & 0xfc0) >> 6) as u8);
        let raw_destination = Square::new((polyglot_move.0 & 0x3f) as u8);
        let promotion = (polyglot_move.0 & 0x7000) >> 12;

        let moving_piece = board
            .get_piece_on_square(&origin)
            .expect("Polyglot move origin square has no piece");

        // polyglot encodes castling as "king captures own rook"
        let is_castling = moving_piece.piece == Pieces::KING
            && match board.get_piece_on_square(&raw_destination) {
                Some(target) => target.piece == Pieces::ROOK && target.color == moving_piece.color,
                None => false,
            };

        let mut output = if is_castling {
            let king_file = if raw_destination.get_file() > origin.get_file() {
                6
            } else {
                2
            };
            let destination = Square::new(origin.get_rank() * 8 + king_file);
            let mut castling_move = Move::from_origin_and_destination(&destination, &origin);
            castling_move.set_castling();
            castling_move
        } else {
            Move::from_origin_and_destination(&raw_destination, &origin)
        };

        if moving_piece.piece == Pieces::PAWN && board.state.en_passant == Some(raw_destination) {
            output.set_en_passant();
        }

        if promotion != 0 {
            output.set_promotion(match promotion {
                1 => Pieces::KNIGHT,
                2 => Pieces::BISHOP,
                3 => Pieces::ROOK,
                4 => Pieces::QUEEN,
                _ => panic!("Unexpected polyglot promotion piece value {}", promotion),
            });
        }

        output
    }

    pub fn is_en_passant_capture(&self, board: &Board) -> bool {
        board.state.en_passant == Some(self.get_destination())
            && board
                .get_piece_on_square(&self.get_origin())
                .is_some_and(|piece| piece.piece == Pieces::PAWN)
    }

    pub fn is_capture(&self, board: &Board) -> bool {
        board.colors[board.state.opponent].read_square(&self.get_destination())
            || self.is_en_passant_capture(board)
    }

    pub fn is_advanced_pawn_push(&self, board: &Board) -> bool {
        let is_pawn_push =
            board.pieces[board.state.turn][Pieces::PAWN].read_square(&self.get_origin());
        if !is_pawn_push {
            return false;
        }
        let destination_rank = self.get_destination().get_rank();
        let relative_rank = if board.state.turn == Color::WHITE {
            destination_rank
        } else {
            7 - destination_rank
        };

        relative_rank >= 5
    }
}

impl PartialEq for Move {
    fn eq(&self, other: &Self) -> bool {
        (self.0 & 0x3FFF) == (other.0 & 0x3FFF)
    }
}

impl Eq for Move {}

impl Hash for Move {
    fn hash<H: Hasher>(&self, state: &mut H) {
        state.write_u16(self.0 & 0x3FFF);
    }
}

impl Default for Move {
    fn default() -> Self {
        Self::new()
    }
}

impl fmt::Debug for Move {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self)?;

        Ok(())
    }
}

impl Display for Move {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.to_long_string())
    }
}

#[cfg(test)]
mod test_moves_utils {
    use super::*;
    use crate::utils::zobrist::ZobristHasher;

    fn square(name: &str) -> Square {
        Square::parse(name).unwrap()
    }

    fn convert(fen: &str, origin: &str, destination: &str, promotion: u16) -> Move {
        let hasher = ZobristHasher::load();
        let board = Board::from_fen(fen, &hasher).unwrap();
        let polyglot_move = PolyglotMove(
            (promotion << 12) | (square(origin).as_u16() << 6) | square(destination).as_u16(),
        );
        Move::from_polyglot_move(&polyglot_move, &board)
    }

    #[test]
    fn long_string_round_trips() {
        for text in ["e2e4", "a1h8", "a7a8q", "b7b8r", "c2c1b", "h2h1n"] {
            assert_eq!(Move::from_long_str(text).to_long_string(), text);
        }
    }

    #[test]
    fn equality_ignores_the_special_move_flags() {
        let plain = Move::from_long_str("e1g1");
        let mut castling = plain;
        castling.set_castling();
        assert!(plain == castling);
    }

    #[test]
    fn polyglot_castling_becomes_a_two_square_king_move() {
        let white = "r3k2r/8/8/8/8/8/8/R3K2R w KQkq - 0 1";
        let black = "r3k2r/8/8/8/8/8/8/R3K2R b KQkq - 0 1";
        for (fen, origin, rook, expected) in [
            (white, "e1", "h1", "e1g1"),
            (white, "e1", "a1", "e1c1"),
            (black, "e8", "h8", "e8g8"),
            (black, "e8", "a8", "e8c8"),
        ] {
            let converted = convert(fen, origin, rook, 0);
            assert_eq!(converted.to_long_string(), expected);
            assert_eq!(converted.special_move(), 3);
        }
    }

    #[test]
    fn polyglot_promotion_piece_is_translated() {
        let fen = "4k3/P7/8/8/8/8/8/4K3 w - - 0 1";
        for (promotion, expected) in [(1, "a7a8n"), (2, "a7a8b"), (3, "a7a8r"), (4, "a7a8q")] {
            assert_eq!(
                convert(fen, "a7", "a8", promotion).to_long_string(),
                expected
            );
        }
    }

    #[test]
    fn polyglot_en_passant_is_flagged() {
        let converted = convert("4k3/8/8/3pP3/8/8/8/4K3 w - d6 0 1", "e5", "d6", 0);
        assert_eq!(converted.to_long_string(), "e5d6");
        assert_eq!(converted.special_move(), 2);
    }
}
