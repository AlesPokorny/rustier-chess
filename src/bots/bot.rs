use std::{
    collections::HashMap,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    thread,
    time::{Duration, Instant},
};

use itertools::Itertools;
use rand::{rng, rngs::ThreadRng};

use crate::{
    board::Board,
    bots::{eval::evaluation::Evaluation, openings::OpeningBook},
    moves::{move_mask_gen::MoveGenMasks, moves_utils::Move},
    types::piece::{Pieces, PIECE_VALUES_SETTING},
    utils::zobrist::{ZobristBuildHasher, ZobristHash, ZobristHasher},
};

use super::time_control::TimeControl;

const MIN_VALUE: i32 = -1_000_000;
const MAX_VALUE: i32 = 1_000_000;
const CHECKMATE_SCORE: i32 = 990_000;
const MATE_THRESHOLD: i32 = CHECKMATE_SCORE - 1_000;
const HISTORY_MAX: i32 = 1_000_000;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Bound {
    Exact,
    Lower,
    Upper,
}

#[derive(Clone, Copy)]
struct TranspositionEntry {
    depth: u8,
    score: i32,
    bound: Bound,
    best_move: Move,
}

fn score_to_tt(score: i32, ply: i32) -> i32 {
    if score > MATE_THRESHOLD {
        score + ply
    } else if score < -MATE_THRESHOLD {
        score - ply
    } else {
        score
    }
}

fn score_from_tt(score: i32, ply: i32) -> i32 {
    if score > MATE_THRESHOLD {
        score - ply
    } else if score < -MATE_THRESHOLD {
        score + ply
    } else {
        score
    }
}

const DEFAULT_HASH_MB: usize = 64;

fn entries_for(megabytes: usize) -> usize {
    megabytes * 1024 * 1024 / size_of::<(ZobristHash, TranspositionEntry)>()
}

fn uci_score(score: i32) -> String {
    let moves_to_mate = (CHECKMATE_SCORE - score.abs() + 1) / 2;
    if score > MATE_THRESHOLD {
        format!("mate {}", moves_to_mate)
    } else if score < -MATE_THRESHOLD {
        format!("mate -{}", moves_to_mate)
    } else {
        format!("cp {}", score)
    }
}

fn n_plies_to_reduce(depth: u8, move_index: usize) -> u8 {
    ((depth as f64).ln() * (move_index as f64).ln() / 2.25 + 0.75) as u8
}

#[derive(Default)]
pub struct SearchLimits {
    pub depth: Option<u8>,
    pub nodes: Option<u64>,
    pub mate: Option<u8>,
    pub root_moves: Vec<Move>,
}

pub struct Bot {
    history: [[[i32; 64]; 64]; 2],
    transposition_table: HashMap<ZobristHash, TranspositionEntry, ZobristBuildHasher>,
    piece_values: [i32; 6],
    max_depth: u8,
    limits: SearchLimits,
    node_stop: Option<u64>,
    evaluation: Evaluation,
    time_control: TimeControl,
    opening_book: OpeningBook,
    own_book: bool,
    max_entries: usize,
    rng: ThreadRng,
    stop_flag: Arc<AtomicBool>,
    killers: [[Move; 2]; 256], // u8::MAX = stupidly a lot but it doesn't take much space
    nodes_searched: u64,
}

impl Bot {
    pub fn with_depth(
        max_depth: u8,
        time_control: TimeControl,
        move_gen_masks: &MoveGenMasks,
    ) -> Self {
        let mut piece_values = [0; 6];
        for (piece, value) in PIECE_VALUES_SETTING {
            piece_values[piece] = value;
        }
        Self {
            history: [[[0; 64]; 64]; 2],
            transposition_table: HashMap::with_capacity_and_hasher(
                1000,
                ZobristBuildHasher::default(),
            ),
            piece_values,
            max_depth,
            limits: SearchLimits::default(),
            node_stop: None,
            evaluation: Evaluation::new(move_gen_masks),
            time_control,
            opening_book: OpeningBook::load(),
            own_book: true,
            max_entries: entries_for(DEFAULT_HASH_MB),
            rng: rng(),
            stop_flag: Arc::new(AtomicBool::new(false)),
            killers: [[Move::new(); 2]; 256],
            nodes_searched: 0,
        }
    }

    pub fn new(move_gen_masks: &MoveGenMasks) -> Self {
        Self::with_depth(32, TimeControl::new(0, 0, 0, 0, Some(3000)), move_gen_masks)
    }

    pub fn nodes_searched(&self) -> u64 {
        self.nodes_searched
    }

    pub fn reset(&mut self) {
        self.transposition_table.clear();
        self.nodes_searched = 0;
        self.history = [[[0; 64]; 64]; 2];
    }

    pub fn set_limits(&mut self, limits: SearchLimits) {
        self.limits = limits
    }

    pub fn set_time_control(&mut self, time_control: TimeControl) {
        self.time_control = time_control
    }

    pub fn set_own_book(&mut self, own_book: bool) {
        self.own_book = own_book
    }

    pub fn set_hash_size(&mut self, megabytes: usize) {
        self.max_entries = entries_for(megabytes.clamp(1, 1024));
        self.transposition_table = HashMap::default();
    }

    fn store(&mut self, hash: ZobristHash, entry: TranspositionEntry) {
        if self.transposition_table.len() >= self.max_entries
            && !self.transposition_table.contains_key(&hash)
        {
            self.transposition_table.clear();
        }
        self.transposition_table.insert(hash, entry);
    }

    fn count_node(&mut self) {
        self.nodes_searched += 1;
        if self
            .node_stop
            .is_some_and(|node_stop| self.nodes_searched >= node_stop)
        {
            self.stop_flag.store(true, Ordering::Relaxed);
        }
    }

    fn hash_full(&self) -> usize {
        (self.transposition_table.len() * 1000 / self.max_entries).min(1000)
    }

    fn principal_variation(
        &self,
        board: &mut Board,
        move_gen_masks: &MoveGenMasks,
        hasher: &ZobristHasher,
        first_move: Move,
        depth: u8,
    ) -> String {
        let mut line = Vec::new();
        let mut undo = Vec::new();
        let mut next_move = Some(first_move);

        while let Some(candidate) = next_move {
            let Some(legal_move) = board
                .get_legal_moves(move_gen_masks, hasher)
                .into_iter()
                .find(|legal_move| *legal_move == candidate)
            else {
                break;
            };
            line.push(legal_move.to_long_string());
            undo.push(board.make_move(&legal_move, hasher));

            if line.len() >= depth as usize || board.check_repeat_draw() {
                break;
            }
            next_move = self
                .transposition_table
                .get(&board.zobrist)
                .filter(|entry| entry.bound == Bound::Exact)
                .map(|entry| entry.best_move);
        }

        while let Some(helper) = undo.pop() {
            board.unmake_move(helper);
        }
        line.join(" ")
    }

    fn mvv_lva_score(&self, board: &Board, the_move: &Move) -> i32 {
        match board.get_piece_on_square(&the_move.get_destination()) {
            Some(victim) => {
                let attacker_value = board
                    .get_piece_on_square(&the_move.get_origin())
                    .map_or(0, |attacker| self.piece_values[attacker.piece]);
                self.piece_values[victim.piece] * 10 - attacker_value
            }
            None if the_move.is_en_passant_capture(board) => self.piece_values[Pieces::PAWN] * 9,
            None => 0,
        }
    }

    fn quiescence(
        &mut self,
        mut alpha: i32,
        beta: i32,
        board: &mut Board,
        move_gen_masks: &MoveGenMasks,
        hasher: &ZobristHasher,
        ply: i32,
    ) -> (i32, u64) {
        if board.is_insufficient_material() {
            return (0, 1);
        }
        if self.stop_flag.load(Ordering::Relaxed) {
            return (0, 0);
        }
        self.count_node();

        let is_in_check = board.is_check(move_gen_masks);

        let mut best_value = if is_in_check {
            -CHECKMATE_SCORE + ply
        } else {
            self.evaluation.calculate_score(board, move_gen_masks)
        };
        if !is_in_check && best_value >= beta {
            return (best_value, 1);
        }

        let legal_moves = board.get_legal_moves(move_gen_masks, hasher);

        if legal_moves.is_empty() {
            let score = if is_in_check {
                -CHECKMATE_SCORE + ply
            } else {
                0
            };
            return (score, 1);
        }

        let mut nodes_checked = 1;

        if !is_in_check && alpha < best_value {
            alpha = best_value;
        }

        let mut moves_to_search = legal_moves;

        if !is_in_check {
            // captures
            moves_to_search = moves_to_search
                .into_iter()
                .filter(|legal_move| {
                    legal_move.is_capture(board)
                        || (legal_move.special_move() == 1
                            && legal_move.get_promotion_piece() == Pieces::QUEEN)
                })
                .sorted_by_key(|the_move| -self.mvv_lva_score(board, the_move))
                .collect();
        }

        for new_move in moves_to_search {
            let unmake_move_helper = board.make_move(&new_move, hasher);
            let (opponent_score, nodes) =
                self.quiescence(-beta, -alpha, board, move_gen_masks, hasher, ply + 1);
            board.unmake_move(unmake_move_helper);
            let score = -opponent_score;
            nodes_checked += nodes;

            if score >= beta {
                return (score, nodes_checked);
            }
            if score > best_value {
                best_value = score;
            }

            if score > alpha {
                alpha = score
            }
        }

        (best_value, nodes_checked)
    }

    #[allow(clippy::too_many_arguments)]
    fn alpha_beta(
        &mut self,
        board: &mut Board,
        move_gen_masks: &MoveGenMasks,
        hasher: &ZobristHasher,
        mut alpha: i32,
        beta: i32,
        depth: u8,
        allow_null: bool,
        ply: i32,
    ) -> (i32, u64) {
        if board.is_repeated(2) {
            return (0, 1);
        }

        if board.is_insufficient_material() {
            return (0, 1);
        }

        let is_check = board.is_check(move_gen_masks);

        if board.state.half_moves >= 100
            && (!is_check || !board.get_legal_moves(move_gen_masks, hasher).is_empty())
        {
            return (0, 1);
        }
        // TODO: Figure out a better way to stop instead of returning 0
        if self.stop_flag.load(Ordering::Relaxed) {
            return (0, 0);
        }
        let depth = if is_check && ply < 128 {
            depth.saturating_add(1)
        } else {
            depth
        };
        if depth == 0 {
            return self.quiescence(alpha, beta, board, move_gen_masks, hasher, ply);
        }
        self.count_node();

        let mut tt_move: Option<Move> = None;
        if let Some(entry) = self.transposition_table.get(&board.zobrist) {
            tt_move = Some(entry.best_move);
            if entry.depth >= depth {
                let score = score_from_tt(entry.score, ply);
                match entry.bound {
                    Bound::Exact => return (score, 1),
                    Bound::Lower if score >= beta => return (score, 1),
                    Bound::Upper if score <= alpha => return (score, 1),
                    _ => {}
                }
            }
        }

        let mut nodes_checked = 0;
        let mut legal_moves = board.get_legal_moves(move_gen_masks, hasher);
        if legal_moves.is_empty() {
            return if is_check {
                (-CHECKMATE_SCORE + ply, 1)
            } else {
                (0, 1)
            };
        }

        let [killer_1, killer_2] = self.killers[ply as usize];

        legal_moves.sort_by_key(|the_move| {
            if tt_move == Some(*the_move) {
                return i32::MIN;
            }
            match self.mvv_lva_score(board, the_move) {
                0 if *the_move == killer_1 => -2 * HISTORY_MAX,
                0 if *the_move == killer_2 => -2 * HISTORY_MAX + 1,
                0 => {
                    -self.history[board.state.turn][the_move.get_origin().as_usize()]
                        [the_move.get_destination().as_usize()]
                }
                score => -3 * HISTORY_MAX - score,
            }
        });

        let original_alpha = alpha;
        let mut best_move = legal_moves[0];

        let own_pieces = &board.pieces[board.state.turn];
        let has_pieces = !(own_pieces[Pieces::QUEEN]
            | own_pieces[Pieces::ROOK]
            | own_pieces[Pieces::BISHOP]
            | own_pieces[Pieces::KNIGHT])
            .is_empty();

        if allow_null && has_pieces && depth >= 3 && !is_check {
            let undo = board.make_null_move(hasher);
            let (score, nodes) = self.alpha_beta(
                board,
                move_gen_masks,
                hasher,
                -beta,
                -beta + 1,
                depth - 3,
                false,
                ply + 1,
            );
            board.unmake_null_move(undo);
            nodes_checked += nodes;

            if -score >= beta {
                return (beta, nodes_checked);
            }
        }

        for (move_i, new_move) in legal_moves.iter().enumerate() {
            let is_lmr = move_i >= 3
                && depth >= 3
                && !is_check
                && new_move.special_move() == 0
                && !new_move.is_capture(board)
                && ![killer_1, killer_2].contains(new_move)
                && !new_move.is_advanced_pawn_push(board);

            let unmake_move_helper = board.make_move(new_move, hasher);
            let mut needs_full_search = true;
            let mut score = 0;

            if is_lmr && !board.is_check(move_gen_masks) {
                let n_ply_to_reduce = n_plies_to_reduce(depth, move_i).clamp(1, depth - 2);
                let (opponent_score, nodes) = self.alpha_beta(
                    board,
                    move_gen_masks,
                    hasher,
                    -alpha - 1,
                    -alpha,
                    depth - n_ply_to_reduce - 1,
                    true,
                    ply + 1,
                );

                score = -opponent_score;
                nodes_checked += nodes;
                needs_full_search = -opponent_score > alpha;
            }

            if needs_full_search {
                let (opponent_score, nodes) = self.alpha_beta(
                    board,
                    move_gen_masks,
                    hasher,
                    -beta,
                    -alpha,
                    depth - 1,
                    true,
                    ply + 1,
                );
                nodes_checked += nodes;
                score = -opponent_score;
            }

            board.unmake_move(unmake_move_helper);

            if self.stop_flag.load(Ordering::Relaxed) {
                return (0, nodes_checked);
            }

            if score >= beta {
                let is_quiet = !new_move.is_capture(board) && new_move.special_move() != 1;
                let slot = &mut self.killers[ply as usize];
                if is_quiet && slot[0] != *new_move {
                    slot[1] = slot[0];
                    slot[0] = *new_move;
                }
                if is_quiet {
                    let entry = &mut self.history[board.state.turn]
                        [new_move.get_origin().as_usize()][new_move.get_destination().as_usize()];
                    *entry += depth as i32 * depth as i32;

                    if *entry >= HISTORY_MAX {
                        for value in self.history.as_flattened_mut().as_flattened_mut() {
                            *value /= 2;
                        }
                    }
                }
                best_move = *new_move;
                self.store(
                    board.zobrist,
                    TranspositionEntry {
                        depth,
                        score: score_to_tt(beta, ply),
                        bound: Bound::Lower,
                        best_move,
                    },
                );
                return (beta, nodes_checked);
            }
            if score > alpha {
                alpha = score;
                best_move = *new_move;
            }
        }

        let bound = if alpha > original_alpha {
            Bound::Exact
        } else {
            Bound::Upper
        };
        self.store(
            board.zobrist,
            TranspositionEntry {
                depth,
                score: score_to_tt(alpha, ply),
                bound,
                best_move,
            },
        );

        (alpha, nodes_checked)
    }

    fn get_opening_move(&mut self, board: &Board) -> Option<Move> {
        if !self.own_book {
            return None;
        }

        if let Some(polyglot_move) = self
            .opening_book
            .get_weighted_random_move(&board.zobrist, &mut self.rng)
        {
            return Some(Move::from_polyglot_move(&polyglot_move, board));
        }

        None
    }

    pub fn get_best_move(
        &mut self,
        board: &mut Board,
        move_gen_masks: &MoveGenMasks,
        hasher: &ZobristHasher,
    ) -> Option<Move> {
        let legal_moves = board.get_legal_moves(move_gen_masks, hasher);
        self.limits
            .root_moves
            .retain(|root_move| legal_moves.contains(root_move));
        let fallback_move = *legal_moves.iter().find(|legal_move| {
            self.limits.root_moves.is_empty() || self.limits.root_moves.contains(legal_move)
        })?;

        let use_book = self.limits.root_moves.is_empty()
            && self.limits.nodes.is_none()
            && self.limits.mate.is_none();
        if use_book {
            if let Some(opening_move) = self.get_opening_move(board) {
                println!("info string Playing a book move!");
                return Some(opening_move);
            }
        }

        let move_start = Instant::now();
        let move_max_time =
            self.time_control
                .get_move_time(&board.state.turn, board.state.full_moves) as u128;
        let stop_flag = Arc::clone(&self.stop_flag);
        let time_thread = thread::spawn(move || loop {
            if move_start.elapsed().as_millis() > move_max_time {
                stop_flag.store(true, Ordering::Relaxed);
                return;
            }
            if stop_flag.load(Ordering::Relaxed) {
                return;
            }
            thread::sleep(Duration::from_millis(5));
        });

        let max_depth = self
            .limits
            .depth
            .or(self.limits.mate.map(|moves| moves.saturating_mul(2)))
            .unwrap_or(self.max_depth);
        let mut results: Vec<Move> = Vec::with_capacity(max_depth as usize);

        let nodes_before = self.nodes_searched;
        self.node_stop = self
            .limits
            .nodes
            .map(|nodes| nodes_before.saturating_add(nodes));

        for depth in 1..=max_depth {
            let previous_best = results.last().copied();
            let (best_score, best_move) =
                self.get_best_move_for_depth(depth, board, move_gen_masks, hasher, previous_best);

            let is_mate = best_score > MATE_THRESHOLD;
            if !is_mate && self.stop_flag.load(Ordering::Relaxed) {
                break;
            }

            let nodes = self.nodes_searched - nodes_before;
            let elapsed = move_start.elapsed();
            println!(
                "info depth {} score {} nodes {} time {} nps {} hashfull {} pv {}",
                depth,
                uci_score(best_score),
                nodes,
                elapsed.as_millis(),
                nodes as u128 * 1_000_000 / elapsed.as_micros().max(1),
                self.hash_full(),
                self.principal_variation(board, move_gen_masks, hasher, best_move, depth)
            );

            if is_mate {
                let mate_distance = CHECKMATE_SCORE - best_score;
                if depth >= mate_distance as u8 {
                    self.stop_flag.store(true, Ordering::Relaxed);
                    time_thread.join().unwrap();
                    self.stop_flag.store(false, Ordering::Relaxed);
                    self.node_stop = None;
                    return Some(best_move);
                }
            }
            results.push(best_move);
        }
        self.stop_flag.store(true, Ordering::Relaxed);
        time_thread.join().unwrap();
        self.stop_flag.store(false, Ordering::Relaxed);
        self.node_stop = None;
        results
            .into_iter()
            .rfind(|the_move| the_move != &Move::new())
            .or(Some(fallback_move))
    }

    pub fn get_best_move_for_depth(
        &mut self,
        depth: u8,
        board: &mut Board,
        move_gen_masks: &MoveGenMasks,
        hasher: &ZobristHasher,
        previous_best: Option<Move>,
    ) -> (i32, Move) {
        let mut best_move = (MIN_VALUE, Move::new());
        let mut alpha = MIN_VALUE;
        let beta = MAX_VALUE;
        self.killers = [[Move::new(); 2]; 256];

        for new_move in board
            .get_legal_moves(move_gen_masks, hasher)
            .into_iter()
            .filter(|the_move| {
                self.limits.root_moves.is_empty() || self.limits.root_moves.contains(the_move)
            })
            .sorted_by_key(|the_move| {
                if previous_best == Some(*the_move) {
                    i32::MIN
                } else {
                    -self.mvv_lva_score(board, the_move)
                }
            })
        {
            if self.stop_flag.load(Ordering::Relaxed) {
                break;
            }
            let unmake_move_helper = board.make_move(&new_move, hasher);
            let (opponent_score, _) = self.alpha_beta(
                board,
                move_gen_masks,
                hasher,
                -beta,
                -alpha,
                depth - 1,
                true,
                1,
            );
            board.unmake_move(unmake_move_helper);
            let score = -opponent_score;

            if score == CHECKMATE_SCORE - 1 {
                return (score, new_move);
            }

            if score > alpha {
                alpha = score;
                best_move = (score, new_move);
            }
        }
        best_move
    }

    pub fn stop_handle(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.stop_flag)
    }
}

#[cfg(test)]
mod test_bot_evaluation {
    use super::*;

    #[test]
    fn scratch_does_bot_avoid_qxd2_blunder() {
        let move_gen_masks = MoveGenMasks::load();
        let hasher = ZobristHasher::load();
        // Position right after 27.Kh2, black to move. ...Qxd2 walks into
        // 28.Rxg7+ Kf8 29.Qe7#. Does the current engine still pick it?
        let mut board = Board::from_fen(
            "3r2k1/pQ2R1pp/8/2Pp4/3p4/P6P/3P1PPK/3q4 b - - 0 27",
            &hasher,
        )
        .unwrap();
        let mut bot = Bot::with_depth(6, TimeControl::max(), &move_gen_masks);

        let best_move = bot
            .get_best_move(&mut board, &move_gen_masks, &hasher)
            .unwrap();
        println!("chosen move: {}", best_move.to_long_string());
    }

    #[test]
    fn test_get_best_move_on_terminal_position_returns_none() {
        let move_gen_masks = MoveGenMasks::load();
        let hasher = ZobristHasher::load();
        // Checkmate: no legal moves for black.
        let mut board = Board::from_fen(
            "rnb1kbnr/pppp1ppp/8/4p3/6Pq/5P2/PPPPP2P/RNBQKBNR w KQkq - 1 3",
            &hasher,
        )
        .unwrap();
        let mut bot = Bot::with_depth(3, TimeControl::max(), &move_gen_masks);

        let best_move = bot.get_best_move(&mut board, &move_gen_masks, &hasher);
        assert!(best_move.is_none());
    }

    #[test]
    fn quiescence_explores_available_captures() {
        let move_gen_masks = MoveGenMasks::load();
        let hasher = ZobristHasher::load();
        // White pawn on e4 can capture the undefended black knight on d5.
        let mut board = Board::from_fen(
            "rnbqkbnr/ppp1pppp/8/3n4/4P3/8/PPPP1PPP/RNBQKBNR w KQkq - 0 1",
            &hasher,
        )
        .unwrap();
        let mut bot = Bot::new(&move_gen_masks);

        let (_score, nodes_checked) = bot.quiescence(
            MIN_VALUE,
            MAX_VALUE,
            &mut board,
            &move_gen_masks,
            &hasher,
            0,
        );

        assert!(
            nodes_checked > 1,
            "quiescence should have recursed into the available e4xd5 capture, \
            but only visited the root node"
        );
    }

    #[test]
    fn test_b() {
        let move_gen_masks = MoveGenMasks::load();
        let hasher = ZobristHasher::load();
        let mut board = Board::from_fen(
            "1rb2k2/pppp3R/4pN2/P1P1P1PK/1P1PP3/8/8/8 w - - 0 65",
            &hasher,
        )
        .unwrap();
        let mut time_control = TimeControl::max();
        time_control.set_move_time(300);
        let mut bot = Bot::with_depth(5, time_control, &move_gen_masks);
        let best_move = bot
            .get_best_move(&mut board, &move_gen_masks, &hasher)
            .unwrap();
        println!("{}", best_move.to_long_string())
    }

    #[test]
    fn test_a() {
        let move_gen_masks = MoveGenMasks::load();
        let hasher = ZobristHasher::load();
        let mut board = Board::from_fen("k7/5R2/6Q1/8/8/8/8/5K2 b - - 0 1", &hasher).unwrap();
        let mut bot = Bot::with_depth(10, TimeControl::new(0, 0, 0, 0, Some(10)), &move_gen_masks);

        let the_move = bot
            .get_best_move(&mut board, &move_gen_masks, &hasher)
            .unwrap();
        println!("{}", the_move);

        // let moves = board.get_legal_moves(&move_gen_masks, &hasher);

        // println!("{}", board.position_history.len());
        // println!("{}", board.state.half_moves);

        // println!("{}", board);

        // let best_move = bot.get_best_move(&mut board, &move_gen_masks, &hasher);

        // println!("{}", best_move);
    }

    fn entry() -> TranspositionEntry {
        TranspositionEntry {
            depth: 1,
            score: 0,
            bound: Bound::Exact,
            best_move: Move::new(),
        }
    }

    fn search_score(fen: &str, depth: u8) -> i32 {
        let move_gen_masks = MoveGenMasks::load();
        let hasher = ZobristHasher::load();
        let mut board = Board::from_fen(fen, &hasher).unwrap();
        let mut bot = Bot::with_depth(depth, TimeControl::max(), &move_gen_masks);
        bot.get_best_move_for_depth(depth, &mut board, &move_gen_masks, &hasher, None)
            .0
    }

    #[test]
    fn uci_score_formats_centipawns_and_mates() {
        assert_eq!(uci_score(35), "cp 35");
        assert_eq!(uci_score(-35), "cp -35");
        assert_eq!(uci_score(CHECKMATE_SCORE - 1), "mate 1");
        assert_eq!(uci_score(CHECKMATE_SCORE - 3), "mate 2");
        assert_eq!(uci_score(-CHECKMATE_SCORE + 2), "mate -1");
        assert_eq!(uci_score(-CHECKMATE_SCORE + 4), "mate -2");
    }

    #[test]
    fn mate_scores_are_stored_relative_to_the_node() {
        for score in [CHECKMATE_SCORE - 5, -CHECKMATE_SCORE + 5, 120, -120] {
            assert_eq!(score_from_tt(score_to_tt(score, 3), 3), score);
        }
        assert_eq!(
            score_from_tt(score_to_tt(CHECKMATE_SCORE - 5, 3), 1),
            CHECKMATE_SCORE - 3
        );
        assert_eq!(score_to_tt(120, 3), 120);
    }

    #[test]
    fn search_scores_a_mate_in_one() {
        let score = search_score("k7/5R2/6Q1/8/8/8/8/5K2 w - - 0 1", 3);
        assert_eq!(score, CHECKMATE_SCORE - 1);
    }

    #[test]
    fn search_scores_getting_mated() {
        let score = search_score("k7/5R2/6Q1/8/8/8/8/5K2 b - - 0 1", 4);
        assert_eq!(score, -CHECKMATE_SCORE + 2);
    }

    #[test]
    fn full_transposition_table_is_cleared_for_a_new_position() {
        let move_gen_masks = MoveGenMasks::load();
        let mut bot = Bot::with_depth(1, TimeControl::max(), &move_gen_masks);
        bot.max_entries = 2;
        bot.store(ZobristHash::new(1), entry());
        bot.store(ZobristHash::new(2), entry());
        bot.store(ZobristHash::new(2), entry());
        assert_eq!(bot.transposition_table.len(), 2);

        bot.store(ZobristHash::new(3), entry());
        assert_eq!(bot.transposition_table.len(), 1);
        assert!(bot.transposition_table.contains_key(&ZobristHash::new(3)));
    }

    #[test]
    fn hash_size_is_clamped_and_empties_the_table() {
        let move_gen_masks = MoveGenMasks::load();
        let mut bot = Bot::with_depth(1, TimeControl::max(), &move_gen_masks);
        bot.store(ZobristHash::new(1), entry());

        bot.set_hash_size(0);
        assert_eq!(bot.max_entries, entries_for(1));
        assert!(bot.transposition_table.is_empty());

        bot.set_hash_size(5_000);
        assert_eq!(bot.max_entries, entries_for(1024));
    }

    #[test]
    fn reset_forgets_the_previous_search() {
        let move_gen_masks = MoveGenMasks::load();
        let mut bot = Bot::with_depth(1, TimeControl::max(), &move_gen_masks);
        bot.store(ZobristHash::new(1), entry());
        bot.nodes_searched = 10;

        bot.reset();

        assert!(bot.transposition_table.is_empty());
        assert_eq!(bot.nodes_searched(), 0);
    }

    #[test]
    fn disabled_own_book_gives_no_opening_move() {
        let move_gen_masks = MoveGenMasks::load();
        let hasher = ZobristHasher::load();
        let board = Board::new(&hasher);
        let mut bot = Bot::with_depth(1, TimeControl::max(), &move_gen_masks);
        bot.set_own_book(false);
        assert!(bot.get_opening_move(&board).is_none());
    }

    #[test]
    fn depth_limit_applies_until_it_is_removed() {
        let move_gen_masks = MoveGenMasks::load();
        let hasher = ZobristHasher::load();
        let mut board = Board::new(&hasher);
        let mut bot = Bot::with_depth(4, TimeControl::max(), &move_gen_masks);
        bot.set_own_book(false);

        bot.set_limits(SearchLimits {
            depth: Some(1),
            ..Default::default()
        });
        bot.get_best_move(&mut board, &move_gen_masks, &hasher);
        let limited_nodes = bot.nodes_searched();

        bot.reset();
        bot.set_limits(SearchLimits::default());
        bot.get_best_move(&mut board, &move_gen_masks, &hasher);

        assert!(bot.nodes_searched() > limited_nodes);
    }

    #[test]
    fn search_stopped_before_it_starts_still_returns_a_move() {
        let move_gen_masks = MoveGenMasks::load();
        let hasher = ZobristHasher::load();
        let mut board = Board::new(&hasher);
        let mut bot = Bot::with_depth(4, TimeControl::max(), &move_gen_masks);
        bot.set_own_book(false);
        bot.stop_handle().store(true, Ordering::Relaxed);

        let best_move = bot.get_best_move(&mut board, &move_gen_masks, &hasher);

        assert!(best_move.is_some());
        assert!(bot.transposition_table.is_empty());
        assert!(!bot.stop_flag.load(Ordering::Relaxed));
    }

    #[test]
    fn avoids_walking_into_a_mate_in_five() {
        let move_gen_masks = MoveGenMasks::load();
        let hasher = ZobristHasher::load();
        let mut board = Board::from_fen(
            "r3r1k1/pp1q1p1p/2pb1np1/P2p4/3Pn3/2NBPP2/1PQB1P1P/4RRK1 w - - 1 17",
            &hasher,
        )
        .unwrap();
        let mut bot = Bot::with_depth(10, TimeControl::max(), &move_gen_masks);
        bot.set_own_book(false);

        let best_move = bot
            .get_best_move(&mut board, &move_gen_masks, &hasher)
            .unwrap();

        assert_ne!(best_move.to_long_string(), "f3e4");
    }

    #[test]
    fn hundredth_half_move_is_a_draw() {
        assert_eq!(search_score("7k/8/8/8/8/8/8/KQ6 w - - 99 80", 3), 0);
    }

    #[test]
    fn mate_on_the_hundredth_half_move_still_counts() {
        let score = search_score("k7/5R2/6Q1/8/8/8/8/5K2 w - - 99 80", 3);
        assert_eq!(score, CHECKMATE_SCORE - 1);
    }
}
