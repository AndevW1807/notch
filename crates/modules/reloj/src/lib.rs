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
    let mut published = String::new();
    loop {
        match current_time_label() {
            Ok(time) => {
                if let Some(event) = change(&mut published, time)
                    && let Err(error) = bus.send_event(event)
                {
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

/// Solo avisa cuando cambia el minuto mostrado.
fn change(published: &mut String, time: String) -> Option<Event> {
    if *published == time {
        return None;
    }
    published.clone_from(&time);
    Some(Event::ClockUpdated { time })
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

    #[test]
    fn publishes_only_when_the_minute_changes() {
        let mut published = String::new();
        assert!(change(&mut published, "09:05".into()).is_some());
        assert!(change(&mut published, "09:05".into()).is_none());
        assert!(change(&mut published, "09:06".into()).is_some());
    }
}
