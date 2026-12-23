use std::io::{ErrorKind, Read};
use std::{collections::HashMap, fs::File, hash::BuildHasherDefault, io::BufReader};

use rand::rngs::ThreadRng;
use rand::RngExt;

use crate::moves::moves_utils::PolyglotMove;
use crate::utils::zobrist::ZobristHash;

const OPENING_BOOK_PATH: &str = "./data/openings/book.bin";

type ZobristBuildHasher = BuildHasherDefault<ZobristHash>;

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
        let file = File::open(OPENING_BOOK_PATH).expect("Openings book file not found");
        let mut buf = BufReader::new(file);

        let mut book = HashMap::with_capacity_and_hasher(11_123_374, ZobristBuildHasher::new());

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
