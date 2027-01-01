use notch_core::{HimnosNav, HimnosView};

const MAX_HISTORY: usize = 50;

/// Historial de navegación de Himnos.
#[derive(Debug, Default)]
pub struct Nav {
    pub state: HimnosNav,
    back: Vec<HimnosView>,
    forward: Vec<HimnosView>,
}

impl Nav {
    /// Devuelve `false` si ya se estaba en esa vista.
    pub fn go(&mut self, view: HimnosView) -> bool {
        if view == self.state.view {
            return false;
        }
        let previous = std::mem::replace(&mut self.state.view, view);
        self.back.push(previous);
        if self.back.len() > MAX_HISTORY {
            self.back.remove(0);
        }
        self.forward.clear();
        true
    }

    pub fn back(&mut self) -> bool {
        let Some(view) = self.back.pop() else {
            return false;
        };
        self.forward
            .push(std::mem::replace(&mut self.state.view, view));
        true
    }

    pub fn forward(&mut self) -> bool {
        let Some(view) = self.forward.pop() else {
            return false;
        };
        self.back
            .push(std::mem::replace(&mut self.state.view, view));
        true
    }

    pub fn snapshot(&self) -> HimnosNav {
        HimnosNav {
            can_back: !self.back.is_empty(),
            can_forward: !self.forward.is_empty(),
            ..self.state.clone()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn walks_history() {
        let mut nav = Nav::default();
        assert!(!nav.go(HimnosView::Home));
        assert!(nav.go(HimnosView::Library));
        assert!(nav.back());
        assert!(nav.snapshot().can_forward);
        assert!(nav.forward());
        assert_eq!(nav.state.view, HimnosView::Library);
        nav.back();
        nav.go(HimnosView::Liked);
        assert!(!nav.forward());
    }
}
