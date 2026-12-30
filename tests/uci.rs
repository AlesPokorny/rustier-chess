use std::{
    io::{BufRead, BufReader, Write},
    process::{Child, ChildStdin, Command, Stdio},
    sync::mpsc::{self, Receiver},
    thread,
    time::{Duration, Instant},
};

const TIMEOUT: Duration = Duration::from_secs(60);
const KIWIPETE: &str = "r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/2N2Q1p/PPPBBPPP/R3K2R w KQkq - 0 1";

struct Engine {
    child: Child,
    stdin: Option<ChildStdin>,
    lines: Receiver<String>,
}

impl Engine {
    fn start() -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_rustier-chess-bin"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let stdin = child.stdin.take();
        let stdout = BufReader::new(child.stdout.take().unwrap());
        let (tx, lines) = mpsc::channel();
        thread::spawn(move || {
            for line in stdout.lines().map_while(Result::ok) {
                if tx.send(line).is_err() {
                    break;
                }
            }
        });
        Self {
            child,
            stdin,
            lines,
        }
    }

    fn send(&mut self, command: &str) {
        writeln!(self.stdin.as_mut().unwrap(), "{command}").unwrap();
    }

    fn read_until(&mut self, prefix: &str) -> Vec<String> {
        let mut seen = Vec::new();
        loop {
            let line = self
                .lines
                .recv_timeout(TIMEOUT)
                .unwrap_or_else(|_| panic!("no line starting with {prefix:?}, got {seen:?}"));
            let done = line.starts_with(prefix);
            seen.push(line);
            if done {
                return seen;
            }
        }
    }

    fn assert_exits(&mut self) {
        let start = Instant::now();
        while self.child.try_wait().unwrap().is_none() {
            assert!(start.elapsed() < TIMEOUT, "engine did not exit");
            thread::sleep(Duration::from_millis(10));
        }
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[test]
fn uci_lists_the_options() {
    let mut engine = Engine::start();
    engine.send("uci");
    let lines = engine.read_until("uciok");
    for option in ["OwnBook", "Clear Hash", "Hash"] {
        let expected = format!("option name {option} type ");
        assert!(lines.iter().any(|line| line.starts_with(&expected)));
    }
}

#[test]
fn go_depth_reports_one_info_line_per_depth() {
    let mut engine = Engine::start();
    engine.send("setoption name OwnBook value false");
    engine.send("setoption name Hash value 1");
    engine.send("position startpos");
    engine.send("go depth 3");
    let lines = engine.read_until("bestmove");
    let info: Vec<&String> = lines
        .iter()
        .filter(|line| line.starts_with("info depth"))
        .collect();

    assert_eq!(info.len(), 3);
    for (depth, line) in (1..).zip(info) {
        assert!(line.starts_with(&format!("info depth {depth} score cp ")));
        for field in [" nodes ", " time ", " nps ", " pv "] {
            assert!(line.contains(field), "{line} is missing{field}");
        }
    }
}

#[test]
fn mate_is_reported_in_moves() {
    let mut engine = Engine::start();
    engine.send("position fen k7/5R2/6Q1/8/8/8/8/5K2 w - - 0 1");
    engine.send("go movetime 5000");
    let lines = engine.read_until("bestmove");
    assert!(lines.iter().any(|line| line.contains(" score mate 1 ")));
}

#[test]
fn isready_and_stop_work_during_an_infinite_search() {
    let mut engine = Engine::start();
    engine.send(&format!("position fen {KIWIPETE}"));
    engine.send("go infinite");
    engine.send("isready");
    let before_ready = engine.read_until("readyok");
    assert!(!before_ready.iter().any(|line| line.starts_with("bestmove")));

    engine.send("stop");
    engine.read_until("bestmove");
}

#[test]
fn stop_sent_right_after_go_is_not_lost() {
    let mut engine = Engine::start();
    engine.send(&format!("position fen {KIWIPETE}"));
    engine.send("go infinite");
    engine.send("stop");
    engine.read_until("bestmove");
}

#[test]
fn clock_with_moves_to_go_gives_a_move() {
    let mut engine = Engine::start();
    engine.send(&format!("position fen {KIWIPETE}"));
    engine.send("go wtime 1000 btime 1000 movestogo 1");
    engine.read_until("bestmove");
}

#[test]
fn quit_exits() {
    let mut engine = Engine::start();
    engine.send("quit");
    engine.assert_exits();
}

#[test]
fn closed_stdin_exits() {
    let mut engine = Engine::start();
    engine.stdin = None;
    engine.assert_exits();
}

fn search_without_book(position: &str, go: &str) -> Vec<String> {
    let mut engine = Engine::start();
    engine.send("setoption name OwnBook value false");
    engine.send(position);
    engine.send(go);
    engine.read_until("bestmove")
}

#[test]
fn bad_input_does_not_crash_the_engine() {
    let mut engine = Engine::start();
    for command in [
        "position",
        "position fen",
        "position fen 8/8/8 w - -",
        "position fen 9/8/8/8/8/8/8/8 w - - 0 1",
        "position fen 8/8/8/8/8/8/8/8 w - - 0 1",
        "position fen 4k3/8/8/8/8/8/8/4K3 w - z9 0 1",
        "position startpos moves e2e4 nonsense",
        "position startpos moves e2e9",
        "go depth 1 wtime",
        "go depth x btime -50 movetime",
        "setoption",
    ] {
        engine.send(command);
    }
    engine.send("isready");
    engine.read_until("readyok");
}

#[test]
fn info_line_has_a_full_principal_variation() {
    let lines = search_without_book("position startpos", "go depth 4");
    let last = lines
        .iter()
        .rfind(|line| line.starts_with("info depth 4"))
        .unwrap();
    let pv = last.split(" pv ").nth(1).unwrap();
    assert!(pv.split_whitespace().count() > 1, "{last}");
    assert!(last.contains(" hashfull "));
}

#[test]
fn go_nodes_stops_near_the_limit() {
    let lines = search_without_book("position startpos", "go nodes 20000");
    for line in lines.iter().filter(|line| line.starts_with("info depth")) {
        let nodes: u64 = line
            .split(" nodes ")
            .nth(1)
            .and_then(|rest| rest.split_whitespace().next())
            .unwrap()
            .parse()
            .unwrap();
        assert!(nodes <= 20_000, "{line}");
    }
}

#[test]
fn go_mate_finds_the_mate() {
    let lines = search_without_book("position fen k7/5R2/6Q1/8/8/8/8/5K2 w - - 0 1", "go mate 1");
    assert!(lines.iter().any(|line| line.contains(" score mate 1 ")));
}

#[test]
fn searchmoves_restricts_the_best_move() {
    let lines = search_without_book("position startpos", "go searchmoves a2a3 depth 3");
    assert_eq!(lines.last().unwrap(), "bestmove a2a3");
}
