//! Estado de la interfaz web del notch, que permanece abierta aunque esté oculta.

use notch_core::{Event, HimnosEvent, ModuleId, ModuleInfo, NotchState};

#[derive(Debug, Default)]
pub struct Lifecycle;

impl Lifecycle {
    pub fn is_live(&self) -> bool {
        true
    }
}

/// Estado que necesita una interfaz recién cargada.
pub fn sync_events(
    time: Option<String>,
    state: NotchState,
    visible: bool,
    module: Option<ModuleId>,
    modules: Vec<ModuleInfo>,
    layout: Option<Event>,
) -> Vec<Event> {
    let mut events = Vec::with_capacity(6);
    if let Some(time) = time {
        events.push(Event::ClockUpdated { time });
    }
    events.extend(layout);
    events.push(Event::ModulesChanged { modules });
    events.push(Event::ActiveModuleChanged { module });
    events.push(Event::VisibilityChanged { visible });
    events.push(Event::NotchStateChanged { state });
    events
}

/// Recuerda el avance de la canción mientras la interfaz no lo muestra.
#[derive(Debug, Default)]
pub struct Progress(Option<u64>);

impl Progress {
    /// Devuelve `false` si el evento puede omitirse por ahora.
    pub fn forward(&mut self, event: &HimnosEvent, expanded: bool) -> bool {
        match event {
            HimnosEvent::Progress { position_ms } => {
                self.0 = (!expanded).then_some(*position_ms);
                expanded
            }
            HimnosEvent::PlayerChanged { .. } | HimnosEvent::State(_) => {
                self.0 = None;
                true
            }
            _ => true,
        }
    }

    pub fn take(&mut self) -> Option<Event> {
        self.0
            .take()
            .map(|position_ms| Event::Himnos(HimnosEvent::Progress { position_ms }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shell_stays_live() {
        assert!(Lifecycle.is_live());
    }

    #[test]
    fn sync_replays_shell_state() {
        let modules = vec![ModuleInfo {
            id: ModuleId::Himnos,
            name: "Himnos".into(),
            enabled: true,
        }];
        let layout = Event::LayoutChanged {
            width: 1100,
            height: 680,
        };
        let events = sync_events(
            Some("09:05".into()),
            NotchState::Expanded,
            true,
            Some(ModuleId::Himnos),
            modules.clone(),
            Some(layout.clone()),
        );
        assert_eq!(
            events,
            [
                Event::ClockUpdated {
                    time: "09:05".into()
                },
                layout,
                Event::ModulesChanged { modules },
                Event::ActiveModuleChanged {
                    module: Some(ModuleId::Himnos)
                },
                Event::VisibilityChanged { visible: true },
                Event::NotchStateChanged {
                    state: NotchState::Expanded
                },
            ]
        );
        assert_eq!(
            sync_events(None, NotchState::Idle, true, None, Vec::new(), None).len(),
            4
        );
    }

    #[test]
    fn holds_progress_until_expanded() {
        let mut progress = Progress::default();
        let tick = HimnosEvent::Progress { position_ms: 1500 };
        assert!(progress.forward(&tick, true));
        assert_eq!(progress.take(), None);
        assert!(!progress.forward(&tick, false));
        assert_eq!(progress.take(), Some(Event::Himnos(tick.clone())));

        assert!(!progress.forward(&tick, false));
        assert!(progress.forward(&HimnosEvent::State(Box::default()), false));
        assert_eq!(progress.take(), None);

        let levels = HimnosEvent::Levels {
            bands: vec![12, 40, 8],
        };
        assert!(progress.forward(&levels, false));
        assert!(progress.forward(&levels, true));
    }
}
