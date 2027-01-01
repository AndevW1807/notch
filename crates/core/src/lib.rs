#![forbid(unsafe_code)]

mod config;
mod himnos;

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use anyhow::Context;
use serde::{Deserialize, Serialize};

pub use config::Config;
pub use himnos::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ModuleId {
    Himnos,
}

impl ModuleId {
    /// Clave estable con la que se guarda el módulo en la configuración.
    pub fn key(self) -> &'static str {
        match self {
            Self::Himnos => "himnos",
        }
    }
}

/// App que el usuario puede abrir, activar o desactivar.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModuleInfo {
    pub id: ModuleId,
    pub name: String,
    pub enabled: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum NotchState {
    Idle,
    Preview,
    Expanded,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Command {
    /// La interfaz empezó a escuchar y pide el estado actual.
    Sync,
    SetNotchState {
        state: NotchState,
    },
    HideTemporarily,
    Show,
    Quit,
    OpenModule {
        module: ModuleId,
    },
    CloseModule,
    SetModuleEnabled {
        module: ModuleId,
        enabled: bool,
    },
    Himnos(HimnosCommand),
}

impl Command {
    /// Módulo que debe atender este comando, si le pertenece a alguno.
    pub fn target_module(&self) -> Option<ModuleId> {
        match self {
            Self::Himnos(_) => Some(ModuleId::Himnos),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Event {
    NotchStateChanged {
        state: NotchState,
    },
    /// Tamaño lógico final del notch, hacia el que anima la interfaz.
    LayoutChanged {
        width: u32,
        height: u32,
    },
    VisibilityChanged {
        visible: bool,
    },
    ClockUpdated {
        time: String,
    },
    ActiveModuleChanged {
        module: Option<ModuleId>,
    },
    ModulesChanged {
        modules: Vec<ModuleInfo>,
    },
    Himnos(HimnosEvent),
}

impl Event {
    /// Módulo que publicó este evento, si pertenece a alguno.
    pub fn source_module(&self) -> Option<ModuleId> {
        match self {
            Self::Himnos(_) => Some(ModuleId::Himnos),
            _ => None,
        }
    }
}

pub trait Module: Send + Sync {
    fn name(&self) -> &'static str;

    /// Identificador de una app administrable. Los módulos internos no tienen.
    fn id(&self) -> Option<ModuleId> {
        None
    }

    /// Nombre que se muestra al usuario.
    fn title(&self) -> &'static str {
        self.name()
    }

    fn start(&self, bus: Bus) -> anyhow::Result<()>;

    /// Detiene el módulo y libera sus recursos. Puede volver a iniciarse después.
    fn stop(&self) {}

    /// Detiene el módulo de forma definitiva al cerrar la aplicación.
    fn shutdown(&self) {
        self.stop();
    }
}

struct Entry {
    module: Box<dyn Module>,
    /// Se consulta sin esperar a que termine un arranque o un apagado.
    enabled: AtomicBool,
}

impl Entry {
    fn enabled(&self) -> bool {
        self.enabled.load(Ordering::SeqCst)
    }

    fn start(&self, bus: &Bus) -> anyhow::Result<()> {
        // Se marca antes de arrancar para no descartar sus primeros eventos.
        self.enabled.store(true, Ordering::SeqCst);
        let started = self
            .module
            .start(bus.clone())
            .with_context(|| format!("no se pudo iniciar el módulo {}", self.module.name()));
        if started.is_err() {
            self.enabled.store(false, Ordering::SeqCst);
            if let Some(id) = self.module.id() {
                bus.unsubscribe(id);
            }
        }
        started
    }
}

#[derive(Default)]
pub struct Registry {
    modules: Vec<Entry>,
    /// Ordena arranques y apagados. Vale `true` cuando la aplicación ya cerró.
    closed: Mutex<bool>,
}

impl Registry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register(&mut self, module: Box<dyn Module>) {
        self.modules.push(Entry {
            module,
            enabled: AtomicBool::new(false),
        });
    }

    /// Inicia los módulos internos y las apps que no estén desactivadas.
    pub fn start_all(&self, bus: &Bus, config: &Config) -> anyhow::Result<()> {
        let _closed = self.transition();
        for entry in &self.modules {
            if entry.module.id().is_none_or(|id| config.is_enabled(id)) {
                entry.start(bus)?;
            }
        }
        Ok(())
    }

    pub fn stop_all(&self) {
        let mut closed = self.transition();
        *closed = true;
        for entry in &self.modules {
            entry.module.shutdown();
        }
    }

    /// Arranca o detiene una app. Puede tardar: no debe llamarse desde el hilo de la interfaz.
    pub fn set_enabled(&self, bus: &Bus, id: ModuleId, enabled: bool) -> anyhow::Result<()> {
        let closed = self.transition();
        anyhow::ensure!(!*closed, "la aplicación se está cerrando");
        let entry = self
            .find(id)
            .with_context(|| format!("el módulo {id:?} no está registrado"))?;
        if entry.enabled() == enabled {
            return Ok(());
        }
        if enabled {
            return entry.start(bus);
        }
        entry.enabled.store(false, Ordering::SeqCst);
        bus.unsubscribe(id);
        entry.module.stop();
        Ok(())
    }

    pub fn is_enabled(&self, id: ModuleId) -> bool {
        self.find(id).is_some_and(Entry::enabled)
    }

    /// Apps administrables, en el orden en que se registraron.
    pub fn modules(&self) -> Vec<ModuleInfo> {
        self.modules
            .iter()
            .filter_map(|entry| {
                Some(ModuleInfo {
                    id: entry.module.id()?,
                    name: entry.module.title().to_owned(),
                    enabled: entry.enabled(),
                })
            })
            .collect()
    }

    /// Entrega el comando al módulo suscrito. Devuelve el comando si no es de ningún módulo.
    /// Los comandos de una app desactivada se descartan.
    pub fn route(&self, bus: &Bus, command: Command) -> anyhow::Result<Option<Command>> {
        let Some(target) = command.target_module() else {
            return Ok(Some(command));
        };
        if self.find(target).is_some_and(|entry| !entry.enabled()) {
            return Ok(None);
        }
        bus.deliver(target, command)?;
        Ok(None)
    }

    fn find(&self, id: ModuleId) -> Option<&Entry> {
        self.modules
            .iter()
            .find(|entry| entry.module.id() == Some(id))
    }

    fn transition(&self) -> MutexGuard<'_, bool> {
        self.closed.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

type Routes = Arc<Mutex<HashMap<ModuleId, flume::Sender<Command>>>>;

#[derive(Clone)]
pub struct Bus {
    commands: flume::Sender<Command>,
    events: flume::Sender<Event>,
    routes: Routes,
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
                routes: Routes::default(),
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

    /// Crea el canal por el que un módulo recibe sus comandos.
    pub fn subscribe(&self, module: ModuleId) -> anyhow::Result<flume::Receiver<Command>> {
        let (sender, receiver) = flume::unbounded();
        self.routes
            .lock()
            .map_err(|_| anyhow::anyhow!("las rutas del bus quedaron envenenadas"))?
            .insert(module, sender);
        Ok(receiver)
    }

    /// Cierra el canal de comandos de un módulo.
    pub fn unsubscribe(&self, module: ModuleId) {
        self.routes
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&module);
    }

    fn deliver(&self, module: ModuleId, command: Command) -> anyhow::Result<()> {
        let sender = self
            .routes
            .lock()
            .map_err(|_| anyhow::anyhow!("las rutas del bus quedaron envenenadas"))?
            .get(&module)
            .cloned()
            .with_context(|| format!("el módulo {module:?} no recibe comandos"))?;
        sender
            .send(command)
            .map_err(|_| anyhow::anyhow!("el canal del módulo {module:?} está cerrado"))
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

    #[test]
    fn registry_routes_module_commands() {
        let (bus, _receivers) = Bus::new();
        let registry = Registry::new();
        let command = Command::Himnos(HimnosCommand::Sync);

        assert!(registry.route(&bus, command.clone()).is_err());

        let inbox = bus.subscribe(ModuleId::Himnos).unwrap();
        assert_eq!(registry.route(&bus, command.clone()).unwrap(), None);
        assert_eq!(inbox.recv().unwrap(), command);
        assert_eq!(
            registry.route(&bus, Command::Show).unwrap(),
            Some(Command::Show)
        );
    }

    #[test]
    fn module_messages_use_camel_case() {
        let command: Command = serde_json::from_value(serde_json::json!({
            "type": "himnos",
            "action": "setClientId",
            "clientId": "abc"
        }))
        .unwrap();
        assert_eq!(
            command,
            Command::Himnos(HimnosCommand::SetClientId {
                client_id: "abc".into()
            })
        );

        let event =
            serde_json::to_value(Event::Himnos(HimnosEvent::State(Box::default()))).unwrap();
        assert_eq!(event["type"], "himnos");
        assert_eq!(event["kind"], "state");
        assert_eq!(event["needsClientId"], false);

        let event = serde_json::to_value(Event::ActiveModuleChanged {
            module: Some(ModuleId::Himnos),
        })
        .unwrap();
        assert_eq!(
            event,
            serde_json::json!({ "type": "activeModuleChanged", "module": "himnos" })
        );
    }

    #[test]
    fn snapshot_follows_events() {
        let mut snapshot = HimnosSnapshot::default();
        snapshot.apply(&HimnosEvent::AuthChanged {
            logged_in: false,
            login_pending: true,
            message: "esperando".into(),
        });
        assert!(snapshot.ready && snapshot.login_pending);
        snapshot.apply(&HimnosEvent::LoginFinished { success: false });
        assert!(!snapshot.login_pending);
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
        registry.start_all(&bus, &Config::default()).unwrap();
        assert!(registry.modules().is_empty());

        assert_eq!(
            receivers.events.recv().unwrap(),
            Event::ClockUpdated {
                time: "21:15".into()
            }
        );
    }

    #[derive(Default)]
    struct AppLog {
        inbox: Mutex<Option<flume::Receiver<Command>>>,
        calls: Mutex<Vec<&'static str>>,
        fail: AtomicBool,
    }

    struct AppModule(Arc<AppLog>);

    impl Module for AppModule {
        fn name(&self) -> &'static str {
            "himnos"
        }

        fn id(&self) -> Option<ModuleId> {
            Some(ModuleId::Himnos)
        }

        fn title(&self) -> &'static str {
            "Himnos"
        }

        fn start(&self, bus: Bus) -> anyhow::Result<()> {
            *self.0.inbox.lock().unwrap() = Some(bus.subscribe(ModuleId::Himnos)?);
            anyhow::ensure!(!self.0.fail.load(Ordering::SeqCst), "fallo de prueba");
            self.0.calls.lock().unwrap().push("start");
            Ok(())
        }

        fn stop(&self) {
            self.0.calls.lock().unwrap().push("stop");
        }
    }

    fn app_registry() -> (Registry, Arc<AppLog>) {
        let log = Arc::new(AppLog::default());
        let mut registry = Registry::new();
        registry.register(Box::new(AppModule(log.clone())));
        (registry, log)
    }

    #[test]
    fn registry_toggles_apps() {
        let (bus, _receivers) = Bus::new();
        let (registry, log) = app_registry();
        let id = ModuleId::Himnos;
        let command = Command::Himnos(HimnosCommand::Sync);
        let inbox = || log.inbox.lock().unwrap().clone().unwrap();

        let mut config = Config::default();
        config.set_enabled(id, false);
        registry.start_all(&bus, &config).unwrap();
        assert!(!registry.is_enabled(id));
        assert_eq!(registry.route(&bus, command.clone()).unwrap(), None);

        registry.set_enabled(&bus, id, true).unwrap();
        registry.set_enabled(&bus, id, true).unwrap();
        assert_eq!(
            registry.modules(),
            [ModuleInfo {
                id,
                name: "Himnos".into(),
                enabled: true
            }]
        );
        registry.route(&bus, command.clone()).unwrap();
        assert_eq!(inbox().try_recv().unwrap(), command);

        registry.set_enabled(&bus, id, false).unwrap();
        assert!(inbox().is_disconnected());
        registry.route(&bus, command).unwrap();
        assert!(inbox().is_empty());

        registry.set_enabled(&bus, id, true).unwrap();
        registry.stop_all();
        assert!(registry.set_enabled(&bus, id, false).is_err());
        assert_eq!(
            *log.calls.lock().unwrap(),
            ["start", "stop", "start", "stop"]
        );
    }

    #[test]
    fn failed_start_leaves_the_app_disabled() {
        let (bus, _receivers) = Bus::new();
        let (registry, log) = app_registry();
        log.fail.store(true, Ordering::SeqCst);

        assert!(registry.set_enabled(&bus, ModuleId::Himnos, true).is_err());
        assert!(!registry.is_enabled(ModuleId::Himnos));
        assert!(
            log.inbox
                .lock()
                .unwrap()
                .as_ref()
                .unwrap()
                .is_disconnected()
        );
    }

    #[test]
    fn management_messages_use_camel_case() {
        let command: Command = serde_json::from_value(serde_json::json!({
            "type": "setModuleEnabled",
            "module": "himnos",
            "enabled": false
        }))
        .unwrap();
        assert_eq!(
            command,
            Command::SetModuleEnabled {
                module: ModuleId::Himnos,
                enabled: false
            }
        );
        let event = serde_json::to_value(Event::ModulesChanged {
            modules: vec![ModuleInfo {
                id: ModuleId::Himnos,
                name: "Himnos".into(),
                enabled: true,
            }],
        })
        .unwrap();
        assert_eq!(
            event,
            serde_json::json!({
                "type": "modulesChanged",
                "modules": [{ "id": "himnos", "name": "Himnos", "enabled": true }]
            })
        );
    }
}
