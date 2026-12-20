//! Fenêtre d'une seconde pour les fps : moyenne et 1 % bas (sans Bevy, testable).

/// Durée d'une fenêtre de mesure (s).
const WINDOW: f32 = 1.0;

/// Accumule les frames jusqu'à une seconde, puis renvoie (fps moyen, fps du 1 % le plus lent).
#[derive(Default)]
pub struct FpsWindow {
    elapsed: f32,
    frames: u32,
    deltas: Vec<f32>,
}

impl FpsWindow {
    /// Ajoute une frame de `dt` secondes. Renvoie `Some((moyenne, 1 % bas))` chaque seconde.
    pub fn push(&mut self, dt: f32) -> Option<(f32, f32)> {
        self.elapsed += dt;
        self.frames += 1;
        self.deltas.push(dt);
        if self.elapsed < WINDOW {
            return None;
        }
        self.deltas.sort_by(f32::total_cmp);
        let low_count = self.deltas.len().div_ceil(100).max(1);
        let low = self
            .deltas
            .iter()
            .rev()
            .take(low_count)
            .map(|dt| 1.0 / dt.max(1e-6))
            .sum::<f32>()
            / low_count as f32;
        let stats = (self.frames as f32 / self.elapsed, low);
        *self = Self::default();
        Some(stats)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steady_60_fps_gives_60_average_and_one_percent_low() {
        let mut w = FpsWindow::default();
        let mut out = None;
        for _ in 0..61 {
            out = w.push(1.0 / 60.0).or(out);
        }
        let (avg, low) = out.expect("une seconde doit être écoulée");
        assert!((avg - 60.0).abs() < 1.0, "moyenne {avg}");
        assert!((low - 60.0).abs() < 0.01, "1 % bas {low}");
    }

    #[test]
    fn one_slow_frame_sets_the_one_percent_low() {
        let mut w = FpsWindow::default();
        for _ in 0..90 {
            assert!(w.push(1.0 / 100.0).is_none());
        }
        let (_, low) = w.push(0.2).expect("fin de fenêtre après 1 s");
        assert!((low - 5.0).abs() < 1e-3, "1 % bas {low}");
    }
}
