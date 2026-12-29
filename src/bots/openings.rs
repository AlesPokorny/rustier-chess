use std::io::{ErrorKind, Read};
use std::path::Path;
use std::{collections::HashMap, fs::File, io::BufReader};

use rand::rngs::ThreadRng;
use rand::RngExt;

use crate::moves::moves_utils::PolyglotMove;
use crate::utils::zobrist::{ZobristBuildHasher, ZobristHash};

const OPENING_BOOK_PATH: &str = "./data/openings/book.bin";

pub struct BookEntry {
    polyglot_move: PolyglotMove,
    weight: u16,
}

impl BookEntry {
    fn new(polyglot_move: PolyglotMove, weight: u16) -> Self {
        Self {
            polyglot_move,
            weight,
        }
    }
}
pub struct OpeningBook(HashMap<ZobristHash, Vec<BookEntry>, ZobristBuildHasher>);

impl OpeningBook {
    fn new() -> Self {
        Self(HashMap::default())
    }

    /// polyglot zobrist hash of the position BEFORE the move u64
    /// encoded move u16
    /// relative strength/frequency among moves for the same key u16
    /// GUI learning data - ignore when just reading a book u32
    pub fn load() -> Self {
        let Some(file) = open_book_file() else {
            println!("info string no opening book found");
            return Self::new();
        };
        let n_entries = file.metadata().map_or(0, |data| data.len() as usize / 16);

        let mut buf = BufReader::new(file);

        let mut book = HashMap::with_capacity_and_hasher(n_entries, ZobristBuildHasher::new());

        let mut bytes = [0; 16];

        loop {
            match buf.read(&mut bytes) {
                Ok(0) => break,
                Ok(16) => {
                    let zobrist_hash =
                        ZobristHash::new(u64::from_be_bytes(bytes[0..8].try_into().unwrap()));
                    let polyglot_move =
                        PolyglotMove(u16::from_be_bytes(bytes[8..10].try_into().unwrap()));
                    let weight = u16::from_be_bytes(bytes[10..12].try_into().unwrap());

                    let entry = BookEntry::new(polyglot_move, weight);

                    book.entry(zobrist_hash)
                        .or_insert_with(Vec::new)
                        .push(entry);
                }
                Ok(_) => panic!("Openings book file has weird length"),
                Err(ref e) if e.kind() == ErrorKind::Interrupted => continue,
                Err(e) => panic!("{:?}", e),
            }
        }

        Self(book)
    }

    pub fn get_weighted_random_move(
        &self,
        zobrist: &ZobristHash,
        rng: &mut ThreadRng,
    ) -> Option<PolyglotMove> {
        if let Some(moves) = self.0.get(zobrist) {
            let total_weights: u64 = moves.iter().map(|mv| mv.weight as u64).sum();
            if total_weights == 0 {
                return None;
            }

            let mut goal = rng.random_range(0..total_weights);

            for entry in moves {
                let weight = entry.weight as u64;
                if weight > goal {
                    return Some(entry.polyglot_move);
                }

                goal -= weight;
            }
        }

        None
    }
}

fn open_book_file() -> Option<File> {
    let next_to_program = std::env::current_exe()
        .ok()
        .and_then(|exe| Some(exe.parent()?.join("book.bin")));
    let in_project = Path::new(env!("CARGO_MANIFEST_DIR")).join("data/openings/book.bin");

    next_to_program
        .into_iter()
        .chain([in_project])
        .find_map(|path| File::open(path).ok())
}

#[cfg(test)]
mod test_openings {
    use super::*;

    fn book_with(weights: &[(u16, u16)]) -> OpeningBook {
        let mut book = OpeningBook::new();
        let entries = weights
            .iter()
            .map(|&(mv, weight)| BookEntry::new(PolyglotMove(mv), weight))
            .collect();
        book.0.insert(ZobristHash::new(1), entries);
        book
    }

    fn pick(book: &OpeningBook, hash: u64) -> Option<u16> {
        book.get_weighted_random_move(&ZobristHash::new(hash), &mut rand::rng())
            .map(|mv| mv.0)
    }

    #[test]
    fn unknown_position_has_no_move() {
        assert_eq!(pick(&book_with(&[(7, 1)]), 2), None);
    }

    #[test]
    fn moves_with_zero_weight_are_never_picked() {
        let book = book_with(&[(1, 0), (2, 5), (3, 0)]);
        for _ in 0..100 {
            assert_eq!(pick(&book, 1), Some(2));
        }
    }

    #[test]
    fn position_with_only_zero_weights_has_no_move() {
        assert_eq!(pick(&book_with(&[(1, 0)]), 1), None);
    }
}
