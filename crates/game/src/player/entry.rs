#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(super) enum Phase {
    #[default]
    Approach,
    Open,
    Sit,
    Close,
    Finished,
}

#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub(super) struct Timeline {
    phase: Phase,
    elapsed: f32,
}

const APPROACH: f32 = 0.9;
const OPEN: f32 = 0.45;
const SIT: f32 = 0.6;
const CLOSE: f32 = 0.7;
const SHORT_CLOSE: f32 = 0.2;

impl Timeline {
    pub(super) fn phase(self) -> Phase {
        self.phase
    }

    pub(super) fn advance(&mut self, dt: f32, shorten: bool) -> bool {
        if self.phase == Phase::Finished {
            return true;
        }
        if shorten {
            self.phase = Phase::Close;
            self.elapsed = CLOSE - SHORT_CLOSE;
        }
        self.elapsed += dt.max(0.0);
        let duration = match self.phase {
            Phase::Approach => APPROACH,
            Phase::Open => OPEN,
            Phase::Sit => SIT,
            Phase::Close => CLOSE,
            Phase::Finished => return true,
        };
        if self.elapsed < duration {
            return false;
        }
        self.elapsed = 0.0;
        self.phase = match self.phase {
            Phase::Approach => Phase::Open,
            Phase::Open => Phase::Sit,
            Phase::Sit => Phase::Close,
            Phase::Close | Phase::Finished => Phase::Finished,
        };
        self.phase == Phase::Finished
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normal_transition_takes_between_2_6_and_2_9_seconds() {
        let mut timeline = Timeline::default();
        let mut elapsed = 0.0;
        while !timeline.advance(1.0 / 120.0, false) {
            elapsed += 1.0 / 120.0;
        }
        elapsed += 1.0 / 120.0;
        assert!((2.6..=2.9).contains(&elapsed), "durée : {elapsed}");
    }

    #[test]
    fn another_press_shortens_the_remaining_animation() {
        let mut timeline = Timeline::default();
        let mut elapsed = 0.0;
        while timeline.phase() == Phase::Approach {
            timeline.advance(0.01, false);
            elapsed += 0.01;
        }
        assert!(!timeline.advance(0.01, true));
        elapsed += 0.01;
        while !timeline.advance(0.01, false) {
            elapsed += 0.01;
        }
        elapsed += 0.01;
        assert!(elapsed < 1.3, "transition raccourcie : {elapsed}");
    }
}
