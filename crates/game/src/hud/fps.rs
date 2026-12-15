//! Fenêtre d'une seconde pour les fps : moyenne et pire seconde (sans Bevy, testable).

/// Durée d'une fenêtre de mesure (s).
const WINDOW: f32 = 1.0;

/// Accumule les frames jusqu'à une seconde, puis renvoie (fps moyen, fps minimum).
#[derive(Default)]
pub struct FpsWindow {
    elapsed: f32,
    frames: u32,
    worst_dt: f32,
}

impl FpsWindow {
    /// Ajoute une frame de `dt` secondes. Renvoie `Some((moyenne, minimum))` à la fin de la seconde.
    pub fn push(&mut self, dt: f32) -> Option<(f32, f32)> {
        self.elapsed += dt;
        self.frames += 1;
        self.worst_dt = self.worst_dt.max(dt);
        if self.elapsed < WINDOW {
            return None;
        }
        let stats = (
            self.frames as f32 / self.elapsed,
            1.0 / self.worst_dt.max(1e-6),
        );
        *self = Self::default();
        Some(stats)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steady_60_fps_gives_60_average_and_minimum() {
        let mut w = FpsWindow::default();
        let mut out = None;
        for _ in 0..61 {
            out = w.push(1.0 / 60.0).or(out);
        }
        let (avg, min) = out.expect("une seconde doit être écoulée");
        assert!((avg - 60.0).abs() < 1.0, "moyenne {avg}");
        assert!((min - 60.0).abs() < 0.01, "minimum {min}");
    }

    #[test]
    fn one_slow_frame_sets_the_minimum() {
        let mut w = FpsWindow::default();
        for _ in 0..90 {
            assert!(w.push(1.0 / 100.0).is_none());
        }
        let (_, min) = w.push(0.2).expect("fin de fenêtre après 1 s");
        assert!((min - 5.0).abs() < 1e-3, "minimum {min}");
    }
}
