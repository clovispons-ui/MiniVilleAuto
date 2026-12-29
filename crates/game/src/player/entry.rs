#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(super) enum Phase {
    #[default]
    Approach,
    /// Portière verrouillée : elle attend que `breakin` l'ouvre.
    Force,
    Open,
    Sit,
    Close,
    Finished,
}

#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub(super) struct Timeline {
    phase: Phase,
    elapsed: f32,
    locked: bool,
}

/// L'approche dure le temps de marcher jusqu'à la portière, entre ces deux bornes (s). Bloqué en
/// route, il s'assoit quand même au bout du temps maximal.
const APPROACH_MIN: f32 = 0.25;
const APPROACH_MAX: f32 = 2.6;
const OPEN: f32 = 0.45;
const SIT: f32 = 0.6;
const CLOSE: f32 = 0.7;
const SHORT_CLOSE: f32 = 0.2;

impl Timeline {
    /// La montée dans une voiture verrouillée : il faut forcer la portière avant de l'ouvrir.
    pub(super) fn locked() -> Self {
        Self {
            locked: true,
            ..Self::default()
        }
    }

    /// La portière a cédé.
    pub(super) fn unlock(&mut self) {
        self.locked = false;
        if self.phase == Phase::Force {
            (self.phase, self.elapsed) = (Phase::Open, 0.0);
        }
    }

    pub(super) fn phase(self) -> Phase {
        self.phase
    }

    /// Avance de `dt` ; `arrived` : le joueur est à la portière. Vrai quand tout est fini.
    pub(super) fn advance(&mut self, dt: f32, shorten: bool, arrived: bool) -> bool {
        if self.phase == Phase::Finished {
            return true;
        }
        if self.phase == Phase::Force {
            return false;
        }
        if shorten && !self.locked {
            if self.phase != Phase::Close {
                self.phase = Phase::Close;
                self.elapsed = 0.0;
            }
            // Jamais en arrière : la portière est peut-être déjà presque fermée.
            self.elapsed = self.elapsed.max(CLOSE - SHORT_CLOSE);
        }
        self.elapsed += dt.max(0.0);
        let duration = match self.phase {
            Phase::Approach if arrived => APPROACH_MIN,
            Phase::Approach => APPROACH_MAX,
            Phase::Open => OPEN,
            Phase::Sit => SIT,
            Phase::Close => CLOSE,
            Phase::Force => return false,
            Phase::Finished => return true,
        };
        if self.elapsed < duration {
            return false;
        }
        self.elapsed = 0.0;
        self.phase = match self.phase {
            Phase::Approach if self.locked => Phase::Force,
            Phase::Approach | Phase::Force => Phase::Open,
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

    /// Durée totale quand le joueur atteint la portière au bout de `walk` secondes.
    fn duration(walk: f32) -> f32 {
        let dt = 1.0 / 120.0;
        let mut timeline = Timeline::default();
        let mut elapsed = 0.0;
        loop {
            elapsed += dt;
            if timeline.advance(dt, false, elapsed >= walk) {
                return elapsed;
            }
        }
    }

    #[test]
    fn the_approach_lasts_as_long_as_the_walk_but_never_forever() {
        let rest = OPEN + SIT + CLOSE;
        assert!((duration(0.0) - APPROACH_MIN - rest).abs() < 0.05);
        assert!((duration(1.5) - 1.5 - rest).abs() < 0.05);
        assert!((duration(60.0) - APPROACH_MAX - rest).abs() < 0.05);
    }

    /// Verrouillée, la portière attend, même si on s'impatiente.
    #[test]
    fn a_locked_door_waits_until_it_is_forced() {
        let mut timeline = Timeline::locked();
        for _ in 0..1000 {
            assert!(!timeline.advance(0.01, true, true));
        }
        assert_eq!(timeline.phase(), Phase::Force);
        timeline.unlock();
        assert_eq!(timeline.phase(), Phase::Open);
        let mut left = 0.0;
        while !timeline.advance(0.01, false, true) {
            left += 0.01;
        }
        assert!((left - OPEN - SIT - CLOSE).abs() < 0.05, "{left}");
    }

    #[test]
    fn another_press_shortens_the_remaining_animation() {
        let mut timeline = Timeline::default();
        let mut elapsed = 0.0;
        while timeline.phase() == Phase::Approach {
            timeline.advance(0.01, false, elapsed > 0.8);
            elapsed += 0.01;
        }
        assert!(!timeline.advance(0.01, true, true));
        elapsed += 0.01;
        while !timeline.advance(0.01, false, true) {
            elapsed += 0.01;
        }
        elapsed += 0.01;
        assert!(elapsed < 1.3, "transition raccourcie : {elapsed}");
    }

    #[test]
    fn a_press_at_the_very_end_does_not_lengthen_the_animation() {
        let mut timeline = Timeline::default();
        while timeline.phase() != Phase::Close {
            timeline.advance(0.01, false, true);
        }
        timeline.advance(CLOSE - 0.05, false, true);
        assert!(!timeline.advance(0.01, true, true));
        assert!(timeline.advance(0.05, false, true), "portière déjà fermée");
    }
}
