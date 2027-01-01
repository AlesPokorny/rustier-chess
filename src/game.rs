use crate::board::Board;
use crate::bots::bot::{Bot, SearchLimits};
use crate::bots::time_control::TimeControl;
use crate::moves::moves_utils::Move;
use crate::types::piece::Pieces;
use crate::{moves::move_mask_gen::MoveGenMasks, utils::zobrist::ZobristHasher};

use std::io::stdin;
use std::process;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;
use std::thread;

pub struct UCIGame {
    move_gen_masks: MoveGenMasks,
    hasher: ZobristHasher,
    bot: Bot,
    board: Board,
    searching: Arc<AtomicBool>,
}

impl UCIGame {
    pub fn new() -> Self {
        let hasher = ZobristHasher::load();
        let move_gen_masks = MoveGenMasks::load();
        let bot = Bot::new(&move_gen_masks);
        Self {
            move_gen_masks,
            hasher: ZobristHasher::load(),
            bot,
            board: Board::new(&hasher),
            searching: Arc::new(AtomicBool::new(false)),
        }
    }

    pub fn uci_io_loop(&mut self) {
        let (tx, rx) = mpsc::channel();
        let stop_flag = self.bot.stop_handle();
        let searching = self.searching.clone();

        let io_thread = thread::spawn(move || loop {
            let mut input = String::new();
            let bytes_read = stdin().read_line(&mut input).unwrap_or(0);
            input = input.trim().to_owned();
            if input.split_whitespace().next() == Some("go") {
                stop_flag.store(false, Ordering::Relaxed);
                searching.store(true, Ordering::Relaxed);
            } else if input == "isready" && searching.load(Ordering::Relaxed) {
                println!("readyok");
                continue;
            } else if input == "stop" {
                stop_flag.store(true, Ordering::Relaxed);
            } else if bytes_read == 0 || input == "quit" {
                process::exit(0);
            }

            tx.send(input).unwrap();
        });

        self.receive_command(rx);

        io_thread.join().unwrap();
    }

    fn receive_command(&mut self, rx: Receiver<String>) {
        loop {
            if let Ok(input) = rx.recv() {
                if !input.is_empty() {
                    self.handle_command(input, &rx);
                }
            }
        }
    }

    fn handle_command(&mut self, input: String, rx: &Receiver<String>) {
        let mut input: Vec<&str> = input.split_whitespace().collect();
        let command = input.remove(0);

        match command {
            "debug" => (),
            "go" => self.uci_go(input, rx),
            "isready" => self.uci_is_ready(),
            "ponderhit" => (), // later (or never)
            "position" => self.uci_position(input),
            "setoption" => self.uci_set_option(input),
            "stop" => (), // done in uci_io_loop
            "uci" => self.uci_uci(),
            "ucinewgame" => self.bot.reset(),
            "quit" => (),                                  // done in uci_io_loop
            "print_board" => println!("\n{}", self.board), // not UCI command
            _ => (),
        }
    }

    fn uci_go(&mut self, args: Vec<&str>, rx: &Receiver<String>) {
        let mut wtime = u32::MAX;
        let mut btime = u32::MAX;
        let mut winc = 0;
        let mut binc = 0;
        let mut move_time: Option<u32> = None;
        let mut limits = SearchLimits::default();
        let mut moves_to_go = None;

        for (i, &arg) in args.iter().enumerate() {
            let value = args.get(i + 1).copied();
            match arg {
                "infinite" => {
                    limits.depth = Some(u8::MAX);
                    move_time = Some(u32::MAX);
                }
                "searchmoves" => {
                    limits.root_moves = args[i + 1..]
                        .iter()
                        .map_while(|text| Move::parse(text))
                        .collect();
                }
                "wtime" => wtime = parse_number(value).unwrap_or(wtime),
                "btime" => btime = parse_number(value).unwrap_or(btime),
                "winc" => winc = parse_number(value).unwrap_or(winc),
                "binc" => binc = parse_number(value).unwrap_or(binc),
                "movestogo" => moves_to_go = parse_number(value),
                "depth" => limits.depth = parse_number(value).map(to_u8),
                "nodes" => limits.nodes = value.and_then(|value| value.parse().ok()),
                "mate" => limits.mate = parse_number(value).map(to_u8),
                "movetime" => move_time = parse_number(value).or(move_time),
                _ => (),
            }
        }

        let time_control =
            TimeControl::new(wtime, btime, winc, binc, move_time).with_moves_to_go(moves_to_go);

        self.bot.set_time_control(time_control);
        self.bot.set_limits(limits);

        let best_move = self
            .bot
            .get_best_move(&mut self.board, &self.move_gen_masks, &self.hasher);

        if args.contains(&"infinite") {
            while rx.recv().is_ok_and(|line| line != "stop") {}
        }
        self.searching.store(false, Ordering::Relaxed);

        match best_move {
            Some(bot_move) => {
                self.board.make_move(&bot_move, &self.hasher);
                println!("bestmove {}", bot_move.to_long_string());
            }
            // no legal moves: game is already over (checkmate/stalemate)
            None => println!("bestmove 0000"),
        }
    }

    fn uci_uci(&self) {
        println!("id name {}", env!("CARGO_PKG_NAME"));
        println!("id author {}", env!("CARGO_PKG_AUTHORS"));
        println!("option name OwnBook type check default true");
        println!("option name Clear Hash type button");
        println!("option name Hash type spin default 64 min 1 max 1024");
        println!("uciok");
    }

    fn uci_set_option(&mut self, args: Vec<&str>) {
        let line = args.join(" ");
        let Some(option) = line.strip_prefix("name ") else {
            return;
        };
        let (name, value) = option.split_once(" value ").unwrap_or((option, ""));

        match name.to_lowercase().as_str() {
            "ownbook" => self.bot.set_own_book(value == "true"),
            "clear hash" => self.bot.reset(),
            "hash" => {
                if let Ok(megabytes) = value.parse() {
                    self.bot.set_hash_size(megabytes);
                }
            }
            _ => (),
        }
    }

    fn uci_position(&mut self, args: Vec<&str>) {
        let (setup, moves) = match args.iter().position(|&arg| arg == "moves") {
            Some(i) => (&args[..i], &args[i + 1..]),
            None => (&args[..], &[][..]),
        };

        let board = match setup {
            ["startpos"] => Some(Board::new(&self.hasher)),
            ["fen", fields @ ..] => self.board_from_fen_fields(fields),
            _ => None,
        };
        let Some(board) = board else {
            println!("info string invalid position");
            return;
        };
        self.board = board;

        for &text in moves {
            let applied = Move::parse(text).is_some_and(|the_move| {
                self.board
                    .check_and_make_move(&the_move, &self.move_gen_masks, &self.hasher)
            });
            if !applied {
                println!("info string illegal move {text}");
                break;
            }
        }
    }

    fn board_from_fen_fields(&self, fields: &[&str]) -> Option<Board> {
        if !(4..=6).contains(&fields.len()) {
            return None;
        }
        let mut fields = fields.to_vec();
        fields.extend(&["0", "1"][fields.len() - 4..]);

        let board = Board::from_fen(&fields.join(" "), &self.hasher).ok()?;
        board
            .pieces
            .iter()
            .all(|pieces| pieces[Pieces::KING].get_ones().count() == 1)
            .then_some(board)
    }

    fn uci_is_ready(&self) {
        println!("readyok");
    }
}

fn parse_number(value: Option<&str>) -> Option<u32> {
    let number = value?.parse::<i64>().ok()?;
    Some(number.clamp(0, u32::MAX as i64) as u32)
}

fn to_u8(number: u32) -> u8 {
    number.min(u8::MAX as u32) as u8
}

impl Default for UCIGame {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod test_uci_game {
    use super::*;
    use crate::types::piece::Color;
    use std::sync::mpsc::TryRecvError;

    const MATE_IN_ONE: &str = "k7/5R2/6Q1/8/8/8/8/5K2 w - - 0 1";

    fn run(game: &mut UCIGame, commands: &[&str]) {
        let (_tx, rx) = mpsc::channel();
        for command in commands {
            game.handle_command(command.to_string(), &rx);
        }
    }

    fn placement(game: &UCIGame) -> String {
        let fen = game.board.get_fen();
        fen.split_whitespace().next().unwrap().to_owned()
    }

    #[test]
    fn position_applies_the_listed_moves() {
        let mut game = UCIGame::new();
        run(&mut game, &["position startpos moves e2e4 e7e5"]);
        assert_eq!(
            placement(&game),
            "rnbqkbnr/pppp1ppp/8/4p3/4P3/8/PPPP1PPP/RNBQKBNR"
        );

        run(
            &mut game,
            &["position fen r3k2r/8/8/8/8/8/8/R3K2R w KQkq - 0 1 moves e1g1"],
        );
        assert_eq!(placement(&game), "r3k2r/8/8/8/8/8/8/R4RK1");

        run(
            &mut game,
            &["position fen 4k3/P7/8/8/8/8/8/4K3 w - - 0 1 moves a7a8n"],
        );
        assert_eq!(placement(&game), "N3k3/8/8/8/8/8/8/4K3");
    }

    #[test]
    fn position_ignores_an_illegal_move() {
        let mut game = UCIGame::new();
        run(&mut game, &["position startpos moves e2e5"]);
        assert_eq!(
            placement(&game),
            "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR"
        );
    }

    #[test]
    fn go_plays_the_move_on_the_board() {
        let mut game = UCIGame::new();
        run(
            &mut game,
            &["setoption name OwnBook value false", "go depth 2"],
        );
        assert!(game.board.state.turn == Color::BLACK);
    }

    #[test]
    fn go_on_a_finished_game_leaves_the_board_alone() {
        let mut game = UCIGame::new();
        let fen = "rnb1kbnr/pppp1ppp/8/4p3/6Pq/5P2/PPPPP2P/RNBQKBNR w KQkq - 1 3";
        run(&mut game, &[&format!("position fen {fen}"), "go depth 2"]);
        assert_eq!(game.board.get_fen(), fen);
    }

    #[test]
    fn go_infinite_consumes_the_stop_before_answering() {
        let mut game = UCIGame::new();
        run(&mut game, &[&format!("position fen {MATE_IN_ONE}")]);
        let (tx, rx) = mpsc::channel();
        tx.send("stop".to_string()).unwrap();

        game.handle_command("go infinite".to_string(), &rx);

        assert_eq!(rx.try_recv(), Err(TryRecvError::Empty));
        assert!(game.board.state.turn == Color::BLACK);
    }
}
