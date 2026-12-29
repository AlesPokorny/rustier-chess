use crate::types::piece::Color;

const ASSUMED_GAME_LENGTH: u32 = 50;
const MIN_MOVES_TO_GO: u32 = 15;
const SAFETY_BUFFER_MS: u32 = 50;
const MAX_CLOCK_FRACTION: u32 = 4;

pub struct TimeControl {
    wtime: u32,
    btime: u32,
    winc: u32,
    binc: u32,
    move_time: Option<u32>,
    moves_to_go: Option<u32>,
}

impl TimeControl {
    pub fn new(wtime: u32, btime: u32, winc: u32, binc: u32, move_time: Option<u32>) -> Self {
        Self {
            wtime,
            btime,
            winc,
            binc,
            move_time,
            moves_to_go: None,
        }
    }

    pub fn with_moves_to_go(mut self, moves_to_go: Option<u32>) -> Self {
        self.moves_to_go = moves_to_go;
        self
    }

    pub fn get_move_time(&self, turn: &usize, moves_played: u16) -> u32 {
        if let Some(move_time) = self.move_time {
            return move_time;
        }

        let (time, inc) = if turn == &Color::WHITE {
            (self.wtime, self.winc)
        } else {
            (self.btime, self.binc)
        };

        let usable_time = time.saturating_sub(SAFETY_BUFFER_MS);
        let moves_to_go = self
            .moves_to_go
            .unwrap_or_else(|| {
                ASSUMED_GAME_LENGTH
                    .saturating_sub(moves_played as u32)
                    .max(MIN_MOVES_TO_GO)
            })
            .max(1);

        let budget = (usable_time / moves_to_go).saturating_add(inc / 4 * 3);
        let hard_cap = usable_time / moves_to_go.clamp(2, MAX_CLOCK_FRACTION);

        budget.min(hard_cap)
    }

    pub fn max() -> Self {
        Self {
            wtime: u32::MAX,
            btime: u32::MAX,
            winc: u32::MAX,
            binc: u32::MAX,
            move_time: Some(u32::MAX),
            moves_to_go: None,
        }
    }

    #[cfg(test)]
    pub fn set_move_time(&mut self, move_time: u32) {
        self.move_time = Some(move_time);
    }
}

#[cfg(test)]
mod test_time_control {
    use super::*;

    #[test]
    fn explicit_move_time_is_used_verbatim() {
        let time_control = TimeControl::new(60_000, 60_000, 0, 0, Some(1234));
        assert_eq!(time_control.get_move_time(&Color::WHITE, 10), 1234);
    }

    #[test]
    fn gives_more_time_per_move_in_a_long_endgame() {
        let time_control = TimeControl::new(60_000, 60_000, 0, 0, None);
        let early = time_control.get_move_time(&Color::WHITE, 1);
        let late = time_control.get_move_time(&Color::WHITE, 100);
        assert!(late > early);
    }

    #[test]
    fn increment_increases_the_budget() {
        let no_inc = TimeControl::new(60_000, 60_000, 0, 0, None);
        let with_inc = TimeControl::new(60_000, 60_000, 2_000, 0, None);
        assert!(with_inc.get_move_time(&Color::WHITE, 1) > no_inc.get_move_time(&Color::WHITE, 1));
    }

    #[test]
    fn hard_cap_limits_a_single_move_even_with_a_huge_increment() {
        let time_control = TimeControl::new(10_000, 10_000, 100_000, 0, None);
        let move_time = time_control.get_move_time(&Color::WHITE, 1);
        assert!(move_time <= 10_000 / MAX_CLOCK_FRACTION);
    }

    #[test]
    fn never_overflows_or_panics_on_extreme_uci_input() {
        let time_control = TimeControl::new(u32::MAX, u32::MAX, u32::MAX, u32::MAX, None);
        time_control.get_move_time(&Color::WHITE, 0);
        time_control.get_move_time(&Color::BLACK, u16::MAX);
    }

    #[test]
    fn moves_to_go_splits_the_remaining_time() {
        let time_control = TimeControl::new(60_050, 60_050, 0, 0, None).with_moves_to_go(Some(10));
        assert_eq!(time_control.get_move_time(&Color::WHITE, 1), 6_000);
    }

    #[test]
    fn last_move_before_the_time_control_uses_at_most_half_the_clock() {
        for moves_to_go in [0, 1, 2] {
            let time_control =
                TimeControl::new(60_050, 60_050, 0, 0, None).with_moves_to_go(Some(moves_to_go));
            assert_eq!(time_control.get_move_time(&Color::WHITE, 1), 30_000);
        }
    }

    #[test]
    fn huge_clock_with_one_move_to_go_does_not_overflow() {
        let time_control = TimeControl::new(u32::MAX, u32::MAX, u32::MAX, u32::MAX, None)
            .with_moves_to_go(Some(1));
        time_control.get_move_time(&Color::BLACK, 1);
    }
}
