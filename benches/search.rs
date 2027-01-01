use std::time::{Duration, Instant};

use rustier_chess::{
    board::Board,
    bots::{bot::Bot, time_control::TimeControl},
    moves::{move_mask_gen::MoveGenMasks, moves_utils::Move},
    utils::zobrist::ZobristHasher,
};

const DEPTH: u8 = 8;
const RUNS: usize = 3;

const POSITIONS: [(&str, &str); 6] = [
    (
        "middlegame",
        "r1bq1rk1/pp2bppp/2n1pn2/2pp4/3P1B2/2NBPN2/PPQ2PPP/R4RK1 w - - 0 9",
    ),
    (
        "kiwipete",
        "r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/2N2Q1p/PPPBBPPP/R3K2R w KQkq - 0 1",
    ),
    ("rook ending", "8/2p5/3p4/KP5r/1R3p1k/8/4P1P1/8 w - - 0 1"),
    (
        "promotions",
        "r3k2r/Pppp1ppp/1b3nbN/nP6/BBP1P3/q4N2/Pp1P2PP/R2Q1RK1 w kq - 0 1",
    ),
    (
        "tactical",
        "rnbq1k1r/pp1Pbppp/2p5/8/2B5/8/PPP1NnPP/RNBQK2R w KQ - 1 8",
    ),
    (
        "symmetrical",
        "r4rk1/1pp1qppp/p1np1n2/2b1p1B1/2B1P1b1/P1NP1N2/1PP1QPPP/R4RK1 w - - 0 10",
    ),
];

struct Measurement {
    best_move: Move,
    nodes: u64,
    time: Duration,
}

/// Iterative deepening without the opening book or the timer
fn search(
    bot: &mut Bot,
    fen: &str,
    move_gen_masks: &MoveGenMasks,
    hasher: &ZobristHasher,
) -> Measurement {
    let mut board = Board::from_fen(fen, hasher).unwrap();
    bot.reset();

    let start = Instant::now();
    let mut best_move = None;
    for depth in 1..=DEPTH {
        let (_, found) =
            bot.get_best_move_for_depth(depth, &mut board, move_gen_masks, hasher, best_move);
        best_move = Some(found);
    }

    Measurement {
        best_move: best_move.unwrap(),
        nodes: bot.nodes_searched(),
        time: start.elapsed(),
    }
}

fn mega_nodes_per_second(nodes: u64, time: Duration) -> f64 {
    nodes as f64 / time.as_secs_f64() / 1e6
}

fn main() {
    let hasher = ZobristHasher::load();
    let move_gen_masks = MoveGenMasks::load();
    let mut bot = Bot::with_depth(DEPTH, TimeControl::max(), &move_gen_masks);

    let mut rows = Vec::new();
    for (name, fen) in POSITIONS {
        let mut runs: Vec<Measurement> = (0..RUNS)
            .map(|_| search(&mut bot, fen, &move_gen_masks, &hasher))
            .collect();

        assert!(
            runs.iter().all(|run| run.nodes == runs[0].nodes),
            "node count differs between runs of {name}"
        );

        runs.sort_by_key(|run| run.time);
        rows.push((name, runs.swap_remove(RUNS / 2)));
    }

    println!("\ndepth {DEPTH}, median of {RUNS} runs");
    println!(
        "{:<14}{:>12}{:>10}{:>8}  best",
        "position", "nodes", "seconds", "Mnps"
    );

    let mut total_nodes = 0;
    let mut total_time = Duration::ZERO;
    for (name, result) in rows {
        total_nodes += result.nodes;
        total_time += result.time;
        println!(
            "{:<14}{:>12}{:>10.3}{:>8.2}  {}",
            name,
            result.nodes,
            result.time.as_secs_f64(),
            mega_nodes_per_second(result.nodes, result.time),
            result.best_move
        );
    }

    println!(
        "{:<14}{:>12}{:>10.3}{:>8.2}",
        "total",
        total_nodes,
        total_time.as_secs_f64(),
        mega_nodes_per_second(total_nodes, total_time)
    );
}
