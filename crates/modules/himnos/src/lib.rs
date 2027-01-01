#![forbid(unsafe_code)]

mod auth;
mod catalog;
mod config;
mod covers;
mod engine;
mod nav;
mod player;
mod queue;
mod soloist;
mod store;

use std::sync::{Mutex, MutexGuard, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use anyhow::Context;
use notch_core::{Bus, Command, Event, HimnosCommand, HimnosEvent, Module, ModuleId};

pub use covers::{Cover, CoverStore};

/// Espera máxima a que el hilo de Himnos termine al detenerlo.
const STOP_TIMEOUT: Duration = Duration::from_secs(5);
const RUNTIME_TIMEOUT: Duration = Duration::from_secs(1);

#[derive(Default)]
pub struct HimnosModule {
    worker: Mutex<Option<Worker>>,
}

struct Worker {
    bus: Bus,
    /// Al soltarlo se cancela el trabajo del hilo.
    cancel: Option<flume::Sender<()>>,
    /// Se desconecta cuando el hilo termina.
    done: flume::Receiver<()>,
    thread: JoinHandle<()>,
}

impl Worker {
    /// Cancela el trabajo y espera a que termine. Devuelve `false` si se agotó el tiempo.
    fn finish(&mut self, limit: Duration) -> bool {
        self.cancel = None;
        self.bus.unsubscribe(ModuleId::Himnos);
        !matches!(
            self.done.recv_timeout(limit),
            Err(flume::RecvTimeoutError::Timeout)
        )
    }
}

impl HimnosModule {
    fn worker(&self) -> MutexGuard<'_, Option<Worker>> {
        self.worker.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Module for HimnosModule {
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
        let mut worker = self.worker();
        if let Some(previous) = worker.as_mut() {
            // Dos hilos a la vez compartirían el mismo reproductor.
            anyhow::ensure!(
                previous.finish(STOP_TIMEOUT),
                "Himnos todavía se está deteniendo"
            );
        }
        *worker = None;
        soloist::resume();

        let inbox = bus.subscribe(ModuleId::Himnos)?;
        let (cancel, cancelled) = flume::bounded(0);
        let (alive, done) = flume::bounded::<()>(0);
        let thread_bus = bus.clone();
        let thread = thread::Builder::new()
            .name("notch-himnos".into())
            .spawn(move || {
                let _alive = alive;
                if let Err(error) = run(&thread_bus, inbox, &cancelled) {
                    tracing::error!(error = %error, "el módulo Himnos se detuvo");
                    let _ = thread_bus.send_event(Event::Himnos(HimnosEvent::Error {
                        message: error.to_string(),
                    }));
                }
            })
            .context("no se pudo iniciar el hilo de Himnos")?;
        *worker = Some(Worker {
            bus,
            cancel: Some(cancel),
            done,
            thread,
        });
        Ok(())
    }

    fn stop(&self) {
        let mut worker = self.worker();
        if let Some(current) = worker.as_mut() {
            if current.finish(STOP_TIMEOUT) {
                if let Some(finished) = worker.take() {
                    let _ = finished.thread.join();
                }
            } else {
                tracing::warn!("Himnos tardó demasiado en detenerse");
            }
        }
        soloist::suspend();
    }

    fn shutdown(&self) {
        self.stop();
        soloist::shutdown();
    }
}

/// Espera el primer comando antes de crear el runtime y conectar con Spotify.
fn run(
    bus: &Bus,
    inbox: flume::Receiver<Command>,
    cancelled: &flume::Receiver<()>,
) -> anyhow::Result<()> {
    let first = loop {
        let next = flume::Selector::new()
            .recv(cancelled, |_| None)
            .recv(&inbox, |command| command.ok())
            .wait();
        match next {
            None => return Ok(()),
            Some(command) => {
                if let Some(command) = into_himnos(command) {
                    break command;
                }
            }
        }
    };

    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .thread_name("notch-himnos-rt")
        .enable_all()
        .build()
        .context("no se pudo iniciar Tokio para Himnos")?;
    runtime.block_on(engine::run(bus.clone(), first, inbox, cancelled));
    runtime.shutdown_timeout(RUNTIME_TIMEOUT);
    soloist::suspend();
    Ok(())
}

fn into_himnos(command: Command) -> Option<HimnosCommand> {
    match command {
        Command::Himnos(command) => Some(command),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn idle_module_stops_and_starts_again() {
        let (bus, receivers) = Bus::new();
        let module = HimnosModule::default();
        for _ in 0..2 {
            module.start(bus.clone()).unwrap();
            assert!(module.worker().is_some());
            module.stop();
            assert!(module.worker().is_none());
        }
        module.stop();
        assert!(receivers.events.is_empty());
    }

    #[test]
    fn waiting_for_a_stuck_worker_gives_up() {
        let (bus, _receivers) = Bus::new();
        let (alive, done) = flume::bounded::<()>(0);
        let mut worker = Worker {
            bus,
            cancel: None,
            done,
            thread: thread::spawn(|| {}),
        };
        assert!(!worker.finish(Duration::from_millis(10)));
        drop(alive);
        assert!(worker.finish(Duration::from_millis(10)));
    }
}
