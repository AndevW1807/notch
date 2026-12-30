#![forbid(unsafe_code)]

use anyhow::Context;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum NotchState {
    Idle,
    Preview,
    Expanded,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Command {
    SetNotchState { state: NotchState },
    HideTemporarily,
    Show,
    Quit,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Event {
    NotchStateChanged { state: NotchState },
    VisibilityChanged { visible: bool },
    ClockUpdated { time: String },
}

pub trait Module: Send + Sync {
    fn name(&self) -> &'static str;
    fn start(&self, bus: Bus) -> anyhow::Result<()>;
}

#[derive(Default)]
pub struct Registry {
    modules: Vec<Box<dyn Module>>,
}

impl Registry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register(&mut self, module: Box<dyn Module>) {
        self.modules.push(module);
    }

    pub fn start_all(&self, bus: &Bus) -> anyhow::Result<()> {
        for module in &self.modules {
            module
                .start(bus.clone())
                .with_context(|| format!("no se pudo iniciar el módulo {}", module.name()))?;
        }
        Ok(())
    }
}

#[derive(Clone)]
pub struct Bus {
    commands: flume::Sender<Command>,
    events: flume::Sender<Event>,
}

pub struct BusReceivers {
    pub commands: flume::Receiver<Command>,
    pub events: flume::Receiver<Event>,
}

impl Bus {
    pub fn new() -> (Self, BusReceivers) {
        let (command_tx, command_rx) = flume::unbounded();
        let (event_tx, event_rx) = flume::unbounded();
        (
            Self {
                commands: command_tx,
                events: event_tx,
            },
            BusReceivers {
                commands: command_rx,
                events: event_rx,
            },
        )
    }

    pub fn send_command(&self, command: Command) -> anyhow::Result<()> {
        self.commands
            .send(command)
            .context("no se pudo enviar el Command al bus")
    }

    pub fn send_event(&self, event: Event) -> anyhow::Result<()> {
        self.events
            .send(event)
            .context("no se pudo enviar el Event al bus")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bus_delivers_command_and_event() {
        let (bus, receivers) = Bus::new();
        bus.send_command(Command::Show).unwrap();
        bus.send_event(Event::VisibilityChanged { visible: true })
            .unwrap();

        assert_eq!(receivers.commands.recv().unwrap(), Command::Show);
        assert_eq!(
            receivers.events.recv().unwrap(),
            Event::VisibilityChanged { visible: true }
        );
    }

    struct ProbeModule;

    impl Module for ProbeModule {
        fn name(&self) -> &'static str {
            "probe"
        }

        fn start(&self, bus: Bus) -> anyhow::Result<()> {
            bus.send_event(Event::ClockUpdated {
                time: "21:15".into(),
            })
        }
    }

    #[test]
    fn registry_starts_registered_modules() {
        let (bus, receivers) = Bus::new();
        let mut registry = Registry::new();
        registry.register(Box::new(ProbeModule));
        registry.start_all(&bus).unwrap();

        assert_eq!(
            receivers.events.recv().unwrap(),
            Event::ClockUpdated {
                time: "21:15".into()
            }
        );
    }
}
