#![forbid(unsafe_code)]

use std::thread;
use std::time::Duration;

use anyhow::Context;
use notch_core::{Bus, Event, Module};
use time::OffsetDateTime;

pub struct RelojModule;

impl Module for RelojModule {
    fn name(&self) -> &'static str {
        "reloj"
    }

    fn start(&self, bus: Bus) -> anyhow::Result<()> {
        thread::Builder::new()
            .name("notch-reloj".into())
            .spawn(move || run_clock(bus))
            .context("no se pudo iniciar el hilo del reloj")?;
        Ok(())
    }
}

fn run_clock(bus: Bus) {
    loop {
        match current_time_label() {
            Ok(time) => {
                if let Err(error) = bus.send_event(Event::ClockUpdated { time }) {
                    tracing::error!(error = %error, "no se pudo publicar la hora");
                    break;
                }
            }
            Err(error) => {
                tracing::error!(error = %error, "no se pudo leer la hora local");
            }
        }

        thread::sleep(Duration::from_secs(1));
    }
}

pub fn current_time_label() -> anyhow::Result<String> {
    let now = OffsetDateTime::now_local().context("no se pudo obtener la hora local")?;
    Ok(format_clock_label(now.hour(), now.minute()))
}

pub fn format_clock_label(hour: u8, minute: u8) -> String {
    format!("{hour:02}:{minute:02}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_hours_and_minutes_with_padding() {
        assert_eq!(format_clock_label(9, 5), "09:05");
        assert_eq!(format_clock_label(21, 15), "21:15");
    }
}
