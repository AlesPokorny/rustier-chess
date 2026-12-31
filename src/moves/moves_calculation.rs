use crate::board::Board;
use crate::magic::magics::{BISHOP_MAGICS, ROOK_MAGICS};
use crate::moves::move_mask_gen::MoveGenMasks;
use crate::moves::moves_utils::Move;
use crate::types::{bitboard::BitBoard, piece::Color, piece::Pieces, square::Square};

const CASTLING_SHORT_EMPTY: BitBoard = BitBoard(0x60);
const CASTLING_SHORT_SAFE: BitBoard = BitBoard(0x70);
const CASTLING_LONG_EMPTY: BitBoard = BitBoard(0x0E);
const CASTLING_LONG_SAFE: BitBoard = BitBoard(0x1C);
const PROMOTION_PIECES: [usize; 4] = [Pieces::QUEEN, Pieces::KNIGHT, Pieces::ROOK, Pieces::BISHOP];
const ROOK_DIRECTIONS: [(i8, i8); 4] = [(1, 0), (-1, 0), (0, 1), (0, -1)];
const BISHOP_DIRECTIONS: [(i8, i8); 4] = [(1, 1), (1, -1), (-1, 1), (-1, -1)];

pub fn get_king_danger_squares(board: &Board, move_gen_masks: &MoveGenMasks) -> BitBoard {
    let king_square = board.pieces[board.state.turn][Pieces::KING].get_one();
    let occupancy = board.all_pieces ^ BitBoard::zeros_with_one_bit(&king_square);
    let opponent = board.pieces[board.state.opponent];

    let mut danger = BitBoard::zeros();

    for square in opponent[Pieces::KNIGHT].get_ones() {
        danger |= move_gen_masks.knight_moves[square.as_usize()];
    }

    for square in opponent[Pieces::KING].get_ones() {
        danger |= move_gen_masks.king_moves[square.as_usize()];
    }

    for square in (opponent[Pieces::ROOK] | opponent[Pieces::QUEEN]).get_ones() {
        danger |= rook_attacks(&square, occupancy, move_gen_masks);
    }

    for square in (opponent[Pieces::BISHOP] | opponent[Pieces::QUEEN]).get_ones() {
        danger |= bishop_attacks(&square, occupancy, move_gen_masks);
    }

    for square in opponent[Pieces::PAWN].get_ones() {
        danger |= move_gen_masks.pawn_attacks[board.state.opponent][square.as_usize()];
    }

    danger
}

fn get_squares_between(from: &Square, to: &Square) -> BitBoard {
    let file_step = (to.get_file() as i8 - from.get_file() as i8).signum();
    let rank_step = (to.get_rank() as i8 - from.get_rank() as i8).signum();

    let mut result_board = BitBoard::zeros();
    let mut file = from.get_file() as i8 + file_step;
    let mut rank = from.get_rank() as i8 + rank_step;

    while (file, rank) != (to.get_file() as i8, to.get_rank() as i8) {
        result_board.set_one(&Square::new((rank * 8 + file) as u8));
        file += file_step;
        rank += rank_step;
    }

    result_board
}

pub fn get_check_info(board: &Board, move_gen_masks: &MoveGenMasks) -> (u8, BitBoard) {
    let king_square = board.pieces[board.state.turn][Pieces::KING].get_one();
    let opponent = board.pieces[board.state.opponent];

    let attackers = get_attackers(&king_square, board, move_gen_masks);
    if attackers.is_empty() {
        return (0, BitBoard::new(u64::MAX));
    }

    let sliders = opponent[Pieces::ROOK] | opponent[Pieces::BISHOP] | opponent[Pieces::QUEEN];
    let mut check_mask = attackers;
    for checker_square in (attackers & sliders).get_ones() {
        check_mask |= get_squares_between(&king_square, &checker_square);
    }

    (attackers.count_ones() as u8, check_mask)
}

pub fn get_pin_masks(board: &Board) -> [BitBoard; 64] {
    let mut pin_masks = [BitBoard::new(u64::MAX); 64];
    let king_square = board.pieces[board.state.turn][Pieces::KING].get_one();
    let own = board.colors[board.state.turn];
    let opponent = board.pieces[board.state.opponent];

    for (directions, sliders) in [
        (
            ROOK_DIRECTIONS,
            opponent[Pieces::ROOK] | opponent[Pieces::QUEEN],
        ),
        (
            BISHOP_DIRECTIONS,
            opponent[Pieces::BISHOP] | opponent[Pieces::QUEEN],
        ),
    ] {
        for direction in directions {
            let mut file = king_square.get_file() as i8 + direction.0;
            let mut rank = king_square.get_rank() as i8 + direction.1;
            let mut blocker: Option<Square> = None;

            while (0..8).contains(&file) && (0..8).contains(&rank) {
                let square = Square::new((rank * 8 + file) as u8);

                if own.read_square(&square) {
                    if blocker.is_some() {
                        break; // a second own piece blocks the ray: no pin possible
                    }
                    blocker = Some(square);
                } else if board.all_pieces.read_square(&square) {
                    if let Some(pinned_square) = blocker {
                        if sliders.read_square(&square) {
                            pin_masks[pinned_square.as_usize()] =
                                get_squares_between(&king_square, &square)
                                    | BitBoard::zeros_with_one_bit(&square);
                        }
                    }
                    break;
                }

                file += direction.0;
                rank += direction.1;
            }
        }
    }

    pin_masks
}

fn push_pawn_move(moves: &mut Vec<Move>, origin: &Square, destination: &Square) {
    if [0, 7].contains(&destination.get_rank()) {
        for piece in PROMOTION_PIECES {
            let mut promotion_move = Move::from_origin_and_destination(destination, origin);
            promotion_move.set_promotion(piece);
            moves.push(promotion_move);
        }
    } else {
        moves.push(Move::from_origin_and_destination(destination, origin));
    }
}

pub fn get_pawn_moves(square: Square, board: &Board, moves: &mut Vec<Move>) {
    let direction = if board.state.turn == Color::WHITE {
        1_i8
    } else {
        -1
    };
    let occupancy = board.colors[0] | board.colors[1];

    let push_square = square + direction * 8;
    if !occupancy.read_square(&push_square) {
        push_pawn_move(moves, &square, &push_square);

        let base_rank = if board.state.turn == Color::WHITE {
            1
        } else {
            6
        };
        if square.get_rank() == base_rank {
            let double_push_square = square + direction * 16;
            if !occupancy.read_square(&double_push_square) {
                let mut new_move = Move::from_origin_and_destination(&double_push_square, &square);
                new_move.set_en_passant();
                moves.push(new_move);
            }
        }
    }

    let capture_rank = push_square.get_rank() as i8;
    for file_offset in [1, -1] {
        let new_file = square.get_file() as i8 + file_offset;
        if !(0..=7).contains(&new_file) {
            continue;
        }
        let attacking_square = Square::new((capture_rank * 8 + new_file) as u8);
        if board.colors[board.state.opponent].read_square(&attacking_square)
            || board.check_en_passant(&attacking_square)
        {
            push_pawn_move(moves, &square, &attacking_square);
        }
    }
}

pub fn get_knight_moves(
    square: &Square,
    move_gen_masks: &MoveGenMasks,
    board: &Board,
    moves: &mut Vec<Move>,
) {
    moves.extend(
        (move_gen_masks.knight_moves[square.as_usize()] & !board.colors[board.state.turn])
            .get_ones()
            .map(|new_square| Move::from_origin_and_destination(&new_square, square)),
    )
}

fn get_king_moves(
    square: &Square,
    move_gen_masks: &MoveGenMasks,
    board: &Board,
    moves: &mut Vec<Move>,
) {
    moves.extend(
        (move_gen_masks.king_moves[square.as_usize()] & !board.colors[board.state.turn])
            .get_ones()
            .map(|new_square| Move::from_origin_and_destination(&new_square, square)),
    );
    get_castling_moves(square, board, move_gen_masks, moves);
}

pub fn rook_attacks(
    square: &Square,
    occupancy: BitBoard,
    move_gen_masks: &MoveGenMasks,
) -> BitBoard {
    let magic = &ROOK_MAGICS[square.as_usize()];
    move_gen_masks.rook_moves[square.as_usize()][magic.get_index(occupancy)]
}

pub fn bishop_attacks(
    square: &Square,
    occupancy: BitBoard,
    move_gen_masks: &MoveGenMasks,
) -> BitBoard {
    let magic = &BISHOP_MAGICS[square.as_usize()];
    move_gen_masks.bishop_moves[square.as_usize()][magic.get_index(occupancy)]
}

fn get_rook_move_mask(square: &Square, board: &Board, move_gen_masks: &MoveGenMasks) -> BitBoard {
    rook_attacks(square, board.all_pieces, move_gen_masks) & !board.colors[board.state.turn]
}

fn get_slidy_boii_moves(
    square: &Square,
    board: &Board,
    move_gen_masks: &MoveGenMasks,
    piece: usize,
    moves: &mut Vec<Move>,
) {
    let possible_moves = if piece == Pieces::ROOK {
        get_rook_move_mask(square, board, move_gen_masks)
    } else if piece == Pieces::BISHOP {
        get_bishop_move_mask(square, board, move_gen_masks)
    } else {
        get_rook_move_mask(square, board, move_gen_masks)
            | get_bishop_move_mask(square, board, move_gen_masks)
    };

    let all_desitnations = possible_moves.get_ones();

    for new_square in all_desitnations {
        moves.push(Move::from_origin_and_destination(&new_square, square))
    }
}

fn get_bishop_move_mask(square: &Square, board: &Board, move_gen_masks: &MoveGenMasks) -> BitBoard {
    bishop_attacks(square, board.all_pieces, move_gen_masks) & !board.colors[board.state.turn]
}

fn get_castling_moves(
    square: &Square,
    board: &Board,
    move_gen_masks: &MoveGenMasks,
    moves: &mut Vec<Move>,
) {
    let (can_short, can_long) = board.state.castling.can_castle(board.state.turn);
    let back_rank = if board.state.turn == Color::WHITE {
        0
    } else {
        7
    };

    for (allowed, empty, safe, destination_file) in [
        (can_short, CASTLING_SHORT_EMPTY, CASTLING_SHORT_SAFE, 6),
        (can_long, CASTLING_LONG_EMPTY, CASTLING_LONG_SAFE, 2),
    ] {
        if allowed
            && (empty.shift_up(back_rank) & board.all_pieces).is_empty()
            && safe
                .shift_up(back_rank)
                .get_ones()
                .all(|passed| !is_square_attacked(&passed, board, move_gen_masks))
        {
            let destination = Square::new(back_rank * 8 + destination_file);
            let mut castling_move = Move::from_origin_and_destination(&destination, square);
            castling_move.set_castling();
            moves.push(castling_move);
        }
    }
}

fn get_attackers(square: &Square, board: &Board, move_gen_masks: &MoveGenMasks) -> BitBoard {
    let index = square.as_usize();
    let opponent = board.pieces[board.state.opponent];
    let rooks = opponent[Pieces::ROOK] | opponent[Pieces::QUEEN];
    let bishops = opponent[Pieces::BISHOP] | opponent[Pieces::QUEEN];

    (move_gen_masks.knight_moves[index] & opponent[Pieces::KNIGHT])
        | (move_gen_masks.king_moves[index] & opponent[Pieces::KING])
        | (move_gen_masks.pawn_attacks[board.state.turn][index] & opponent[Pieces::PAWN])
        | (rook_attacks(square, board.all_pieces, move_gen_masks) & rooks)
        | (bishop_attacks(square, board.all_pieces, move_gen_masks) & bishops)
}

pub fn is_square_attacked(square: &Square, board: &Board, move_gen_masks: &MoveGenMasks) -> bool {
    !get_attackers(square, board, move_gen_masks).is_empty()
}

pub fn get_all_moves(board: &Board, move_gen_masks: &MoveGenMasks) -> Vec<Move> {
    let mut all_moves: Vec<Move> = Vec::with_capacity(139); // maximum number of moves in a position
    for (piece, piece_board) in board.pieces[board.state.turn].iter().enumerate() {
        let all_squares = piece_board.get_ones();
        for square in all_squares {
            match piece {
                Pieces::PAWN => get_pawn_moves(square, board, &mut all_moves),
                Pieces::BISHOP => get_slidy_boii_moves(
                    &square,
                    board,
                    move_gen_masks,
                    Pieces::BISHOP,
                    &mut all_moves,
                ),
                Pieces::KNIGHT => get_knight_moves(&square, move_gen_masks, board, &mut all_moves),
                Pieces::ROOK => get_slidy_boii_moves(
                    &square,
                    board,
                    move_gen_masks,
                    Pieces::ROOK,
                    &mut all_moves,
                ),
                Pieces::KING => get_king_moves(&square, move_gen_masks, board, &mut all_moves),
                Pieces::QUEEN => get_slidy_boii_moves(
                    &square,
                    board,
                    move_gen_masks,
                    Pieces::QUEEN,
                    &mut all_moves,
                ),
                _ => panic!("That is a weird piece"),
            };
        }
    }

    all_moves
}

#[cfg(test)]
mod test_move_calculation {
    use std::str::FromStr;

    use once_cell::sync::Lazy;

    use crate::{board::Board, types::square::Square, utils::zobrist::ZobristHasher};

    use super::*;

    static HASHER: Lazy<ZobristHasher> = Lazy::new(ZobristHasher::load);

    #[test]
    fn test_get_white_pawn_moves() {
        let square = Square::new(8);
        let board = Board::new(&HASHER);

        let mut moves = Vec::new();
        get_pawn_moves(square, &board, &mut moves);

        assert_eq!(
            moves[0],
            Move::from_origin_and_destination(&Square::new(16), &square)
        );
        let mut new_move = Move::from_origin_and_destination(&Square::new(24), &square);
        new_move.set_en_passant();
        assert_eq!(moves[1], new_move);
    }

    #[test]
    fn test_get_black_pawn_moves() {
        let square = Square::from_str("b7").unwrap();
        let mut board = Board::new(&HASHER);
        board.state.change_turn();

        let mut moves: Vec<Move> = Vec::new();
        get_pawn_moves(square, &board, &mut moves);

        assert_eq!(
            moves[0],
            Move::from_origin_and_destination(&Square::from_str("b6").unwrap(), &square)
        );
        let mut new_move =
            Move::from_origin_and_destination(&Square::from_str("b5").unwrap(), &square);
        new_move.set_en_passant();
        assert_eq!(moves[1], new_move);
    }

    #[test]
    fn test_is_square_attacked() {
        let board = Board::from_fen(
            "r1bqkbnr/pp1p1ppp/2n1p3/2p5/4P3/2N2N2/PPPP1PPP/R1BQKB1R w KQkq - 0 4",
            &HASHER,
        )
        .unwrap();
        let move_gen_masks = MoveGenMasks::load();

        let in_check_positions = ["a5", "d5", "e5", "f5", "e7", "d6", "f6", "d5", "h4"];

        assert!(in_check_positions.into_iter().all(|square_str| {
            let square = Square::from_str(square_str).unwrap();
            is_square_attacked(&square, &board, &move_gen_masks)
        }));

        let not_in_check_positions = ["a3", "g4", "e4", "h5"];

        assert!(!not_in_check_positions.into_iter().any(|square_str| {
            let square = Square::from_str(square_str).unwrap();
            is_square_attacked(&square, &board, &move_gen_masks)
        }));
    }

    #[test]
    fn test_get_castling_moves_black() {
        let board = Board::from_fen(
            "r3k2r/pbpq1ppp/1pnp1n2/2b1p3/4P3/1PNB1N2/PBPPQPPP/R3K2R b KQkq - 3 9",
            &HASHER,
        )
        .unwrap();
        let move_gen_masks = MoveGenMasks::load();
        let king_square = board.pieces[Color::BLACK][Pieces::KING].get_one();

        let mut moves = Vec::new();
        get_castling_moves(&king_square, &board, &move_gen_masks, &mut moves);
        assert_eq!(moves.len(), 2);
        let short = moves.first().unwrap();
        assert_eq!(short.get_destination().to_string(), "g8");
        assert_eq!(short.get_origin().to_string(), "e8");
        assert!(short.special_move() == 3);

        let long = moves.get(1).unwrap();
        assert_eq!(long.get_destination().to_string(), "c8");
        assert_eq!(long.get_origin().to_string(), "e8");
        assert!(short.special_move() == 3);
    }

    #[test]
    fn test_get_castling_moves_white() {
        let board = Board::from_fen(
            "r1b1k2r/pppq1ppp/3p1n2/2b1p3/3nP3/1PNB1N2/PBPPQPPP/R3K2R w KQkq - 6 8",
            &HASHER,
        )
        .unwrap();
        let move_gen_masks = MoveGenMasks::load();
        let king_square = board.pieces[Color::WHITE][Pieces::KING].get_one();

        let mut moves: Vec<Move> = Vec::new();
        get_castling_moves(&king_square, &board, &move_gen_masks, &mut moves);
        assert_eq!(moves.len(), 2);
        let short = moves.first().unwrap();
        assert_eq!(short.get_destination().to_string(), "g1");
        assert_eq!(short.get_origin().to_string(), "e1");
        assert!(short.special_move() == 3);

        let long = moves.get(1).unwrap();
        assert_eq!(long.get_destination().to_string(), "c1");
        assert_eq!(long.get_origin().to_string(), "e1");
        assert!(short.special_move() == 3);
    }

    #[test]
    fn test_get_all_moves() {
        let mut board = Board::new(&HASHER);
        board.state.change_turn();
        let move_gen_masks = MoveGenMasks::load();

        let moves = get_all_moves(&board, &move_gen_masks);
        assert_eq!(moves.len(), 20);
    }
}
