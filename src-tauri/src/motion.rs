//! Coordina el tamaño de la ventana nativa con las animaciones de la interfaz.

use std::time::Duration;

/// Margen para que la interfaz termine de encogerse antes de recortar la ventana.
pub const SETTLE_AFTER: Duration = Duration::from_millis(480);
/// Espacio extra para el rebote mientras la ventana crece.
const OVERSHOOT: f64 = 24.0;

pub type Size = (f64, f64);

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Step {
    /// Tamaño que la ventana debe tener ya.
    pub now: Size,
    /// Marca con la que se ajustará al tamaño final cuando termine la animación.
    pub settle: Option<u64>,
    /// Los clics atraviesan la ventana mientras se recoge.
    pub passthrough: bool,
}

#[derive(Debug, Default)]
pub struct Motion {
    window: Option<Size>,
    target: Size,
    generation: u64,
    pending: bool,
}

impl Motion {
    /// Aplica un tamaño sin animación y descarta cualquier ajuste pendiente.
    pub fn snap(&mut self, size: Size) -> Step {
        self.generation += 1;
        self.pending = false;
        self.window = Some(size);
        self.target = size;
        Step {
            now: size,
            settle: None,
            passthrough: false,
        }
    }

    /// Empieza una transición. `limit` es el mayor tamaño que admite la pantalla.
    pub fn begin(&mut self, target: Size, limit: Size, leaving: bool) -> Step {
        let Some(current) = self.window else {
            return self.snap(target);
        };
        if target == self.target {
            return Step {
                now: current,
                settle: None,
                passthrough: leaving && self.pending,
            };
        }

        let axis = |now: f64, before: f64, after: f64, max: f64| {
            let room = if after > before {
                (after + OVERSHOOT).min(max).max(after)
            } else {
                after
            };
            now.max(room)
        };
        let now = (
            axis(current.0, self.target.0, target.0, limit.0),
            axis(current.1, self.target.1, target.1, limit.1),
        );
        self.generation += 1;
        self.window = Some(now);
        self.target = target;
        self.pending = now != target;
        Step {
            now,
            settle: self.pending.then_some(self.generation),
            passthrough: leaving && self.pending,
        }
    }

    /// Devuelve el tamaño final si la marca sigue vigente.
    pub fn settle(&mut self, mark: u64) -> Option<Size> {
        if !self.pending || mark != self.generation {
            return None;
        }
        self.pending = false;
        self.window = Some(self.target);
        Some(self.target)
    }

    pub fn target(&self) -> Option<Size> {
        self.window.map(|_| self.target)
    }

    pub fn window(&self) -> Option<Size> {
        self.window
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIMIT: Size = (1900.0, 1000.0);
    const IDLE: Size = (420.0, 36.0);
    const HOME: Size = (420.0, 280.0);
    const WIDE: Size = (1100.0, 680.0);

    fn motion(size: Size) -> Motion {
        let mut motion = Motion::default();
        motion.snap(size);
        motion
    }

    #[test]
    fn grows_before_animating() {
        let mut motion = motion(IDLE);
        let step = motion.begin(HOME, LIMIT, false);
        assert_eq!(step.now, (420.0, 280.0 + OVERSHOOT));
        assert_eq!(motion.target(), Some(HOME));
        assert_eq!(motion.settle(step.settle.unwrap()), Some(HOME));
        assert_eq!(motion.window(), Some(HOME));
    }

    #[test]
    fn shrinks_after_animating() {
        let mut motion = motion(WIDE);
        let step = motion.begin(IDLE, LIMIT, true);
        assert_eq!(step.now, WIDE);
        assert!(step.passthrough);
        assert!(motion.begin(IDLE, LIMIT, true).passthrough);
        assert_eq!(motion.settle(step.settle.unwrap()), Some(IDLE));
        assert!(!motion.begin(IDLE, LIMIT, true).passthrough);
    }

    #[test]
    fn covers_both_sizes_when_mixed() {
        let mut motion = motion((400.0, 600.0));
        let step = motion.begin((800.0, 300.0), LIMIT, false);
        assert_eq!(step.now, (800.0 + OVERSHOOT, 600.0));
    }

    #[test]
    fn a_new_change_cancels_the_pending_one() {
        let mut motion = motion(HOME);
        let first = motion.begin(IDLE, LIMIT, true).settle.unwrap();
        let second = motion.begin(HOME, LIMIT, false);
        assert!(!second.passthrough);
        assert_eq!(motion.settle(first), None);
        assert_eq!(motion.settle(second.settle.unwrap()), Some(HOME));

        let third = motion.begin(IDLE, LIMIT, true).settle.unwrap();
        motion.snap(IDLE);
        assert_eq!(motion.settle(third), None);
    }

    #[test]
    fn overshoot_stays_on_screen() {
        let mut motion = motion(IDLE);
        let step = motion.begin(LIMIT, LIMIT, false);
        assert_eq!(step.now, LIMIT);
        assert_eq!(step.settle, None);
    }
}
