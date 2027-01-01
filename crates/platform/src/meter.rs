//! Captura de la salida de audio y niveles por banda para el visualizador.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::Duration;

/// Número de barras del visualizador, de graves a agudos.
pub const BAND_COUNT: usize = 12;

const WINDOW: usize = 1024;
const READ_TIMEOUT: Duration = Duration::from_millis(40);
const OPEN_RETRY: Duration = Duration::from_millis(250);
const MIN_HZ: f32 = 70.0;
/// La captura en vivo pierde energía por encima de ~2 kHz; las 12 barras
/// cubren el rango que sí llega para que se muevan todos los colores.
const MAX_HZ: f32 = 2_200.0;
const DB_FLOOR: f32 = -56.0;
const DB_CEIL: f32 = -10.0;
const BAND_NOISE: f32 = 0.00025;

/// Captura el audio de un proceso, o la salida del sistema, y publica niveles.
pub struct AudioMeter {
    stop: Arc<AtomicBool>,
    levels: Arc<Mutex<[u8; BAND_COUNT]>>,
    thread: Option<JoinHandle<()>>,
}

impl AudioMeter {
    /// Arranca la captura. `pid` es el proceso cuyo audio se quiere seguir.
    pub fn start(pid: Option<u32>) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let levels = Arc::new(Mutex::new([0; BAND_COUNT]));
        let thread = {
            let stop = Arc::clone(&stop);
            let levels = Arc::clone(&levels);
            thread::Builder::new()
                .name("notch-meter".into())
                .spawn(move || capture_loop(pid, &stop, &levels))
                .ok()
        };
        if thread.is_none() {
            tracing::warn!("no se pudo iniciar el hilo del visualizador");
        }
        Self {
            stop,
            levels,
            thread,
        }
    }

    /// Últimos niveles, de 0 a 100.
    pub fn levels(&self) -> [u8; BAND_COUNT] {
        *self.levels.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Drop for AudioMeter {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn capture_loop(pid: Option<u32>, stop: &AtomicBool, levels: &Mutex<[u8; BAND_COUNT]>) {
    let mut smoothed = [0.0_f32; BAND_COUNT];
    let mut envelope = [0.0_f32; BAND_COUNT];
    let mut gain = 1.0_f32;
    while !stop.load(Ordering::SeqCst) {
        match open_capture(pid) {
            Ok(mut capture) => {
                if read_until_stop(
                    &mut capture,
                    stop,
                    levels,
                    &mut smoothed,
                    &mut envelope,
                    &mut gain,
                )
                .is_err()
                {
                    tracing::debug!("se interrumpió la captura del visualizador");
                }
            }
            Err(error) => {
                tracing::debug!(error = %error, "no se pudo abrir la captura del visualizador");
                thread::sleep(OPEN_RETRY);
            }
        }
    }
    store_levels(levels, [0; BAND_COUNT]);
}

fn store_levels(levels: &Mutex<[u8; BAND_COUNT]>, next: [u8; BAND_COUNT]) {
    *levels.lock().unwrap_or_else(PoisonError::into_inner) = next;
}

#[cfg(windows)]
struct Capture {
    manager: capture_system_or_process_audio::CaptureManager,
    format: capture_system_or_process_audio::Format,
    buffer: Vec<u8>,
}

#[cfg(windows)]
fn open_capture(pid: Option<u32>) -> anyhow::Result<Capture> {
    use anyhow::Context;
    use capture_system_or_process_audio::{
        CaptureTarget, DefaultDeviceMode, Discovery, capture_single,
    };

    let target = pid
        .and_then(|pid| {
            Discovery::new()
                .processes(false, true)
                .ok()?
                .into_iter()
                .find(|target| target.pid() == Some(pid))
        })
        .unwrap_or_else(|| CaptureTarget::default_output(DefaultDeviceMode::Follow));

    let manager = capture_single(target).context("no se pudo abrir la captura de audio")?;
    let format = manager
        .output_format()
        .context("la captura de audio no tiene formato")?
        .as_ref()
        .clone();
    let bytes = format
        .byte_count(WINDOW)
        .map_err(|error| anyhow::anyhow!("formato de captura no válido: {error:?}"))?;
    Ok(Capture {
        manager,
        format,
        buffer: vec![0; bytes],
    })
}

#[cfg(not(windows))]
struct Capture;

#[cfg(not(windows))]
fn open_capture(_pid: Option<u32>) -> anyhow::Result<Capture> {
    anyhow::bail!("la captura de audio solo está disponible en Windows")
}

#[cfg(windows)]
fn read_until_stop(
    capture: &mut Capture,
    stop: &AtomicBool,
    levels: &Mutex<[u8; BAND_COUNT]>,
    smoothed: &mut [f32; BAND_COUNT],
    envelope: &mut [f32; BAND_COUNT],
    gain: &mut f32,
) -> anyhow::Result<()> {
    use capture_system_or_process_audio::Stop;

    while !stop.load(Ordering::SeqCst) {
        let read = capture
            .manager
            .read_into(&mut capture.buffer, WINDOW, READ_TIMEOUT);
        match read {
            Ok(result) if result.frames > 0 => {
                let mut samples = mono_samples(&capture.buffer, result.frames, &capture.format);
                apply_gain(&mut samples, gain);
                let bands = shape_bands(
                    &band_magnitudes(&samples, capture.format.rate() as f32),
                    envelope,
                );
                for (slot, value) in smoothed.iter_mut().zip(bands) {
                    let mix = if value > *slot { 0.55 } else { 0.28 };
                    *slot += (value - *slot) * mix;
                }
                store_levels(levels, quantized(smoothed));
            }
            Ok(_) => {}
            Err(_) => break,
        }
    }
    capture.manager.stop(Stop::Drain);
    capture.manager.wait_cleanup(Duration::from_millis(400));
    Ok(())
}

#[cfg(not(windows))]
fn read_until_stop(
    _capture: &mut Capture,
    stop: &AtomicBool,
    _levels: &Mutex<[u8; BAND_COUNT]>,
    _smoothed: &mut [f32; BAND_COUNT],
    _envelope: &mut [f32; BAND_COUNT],
    _gain: &mut f32,
) -> anyhow::Result<()> {
    while !stop.load(Ordering::SeqCst) {
        thread::sleep(OPEN_RETRY);
    }
    Ok(())
}

#[cfg(windows)]
fn mono_samples(
    bytes: &[u8],
    frames: usize,
    format: &capture_system_or_process_audio::Format,
) -> Vec<f32> {
    let channels = usize::from(format.channels().max(1));
    let stride = format.bytes_per_frame();
    let mut samples = Vec::with_capacity(frames);
    for frame in 0..frames {
        let start = frame * stride;
        if start + stride > bytes.len() {
            break;
        }
        let mut sum = 0.0;
        for channel in 0..channels {
            let offset = start + channel * (stride / channels);
            sum += sample_at(&bytes[offset..], format.sample());
        }
        samples.push(sum / channels as f32);
    }
    samples
}

#[cfg(windows)]
fn sample_at(bytes: &[u8], sample: capture_system_or_process_audio::SampleType) -> f32 {
    use capture_system_or_process_audio::SampleType;

    match sample {
        SampleType::F32 if bytes.len() >= 4 => {
            f32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]])
        }
        SampleType::I16 if bytes.len() >= 2 => {
            i16::from_le_bytes([bytes[0], bytes[1]]) as f32 / 32768.0
        }
        SampleType::I32 if bytes.len() >= 4 => {
            i32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) as f32 / 2_147_483_648.0
        }
        SampleType::I24 if bytes.len() >= 3 => {
            let value = i32::from_le_bytes([bytes[0], bytes[1], bytes[2], 0]) >> 8;
            value as f32 / 8_388_608.0
        }
        _ => 0.0,
    }
}

fn apply_gain(samples: &mut [f32], gain: &mut f32) {
    let peak = samples
        .iter()
        .fold(0.0_f32, |max, sample| max.max(sample.abs()));
    let target = if peak > 0.001 {
        (0.82 / peak).clamp(1.0, 18.0)
    } else {
        1.0
    };
    *gain += (target - *gain) * 0.18;
    for sample in samples.iter_mut() {
        *sample = (*sample * *gain).clamp(-1.0, 1.0);
    }
}

#[cfg(test)]
fn band_levels(samples: &[f32], rate: f32) -> [f32; BAND_COUNT] {
    let mut envelope = [0.0; BAND_COUNT];
    shape_bands(&band_magnitudes(samples, rate), &mut envelope)
}

fn band_magnitudes(samples: &[f32], rate: f32) -> [f32; BAND_COUNT] {
    let mut bands = [0.0; BAND_COUNT];
    if samples.len() < 32 || rate <= 0.0 {
        return bands;
    }
    let nyquist = rate * 0.45;
    let max_hz = MAX_HZ.min(nyquist);
    for (index, band) in bands.iter_mut().enumerate() {
        let t0 = index as f32 / BAND_COUNT as f32;
        let t1 = (index + 1) as f32 / BAND_COUNT as f32;
        let low = MIN_HZ * (max_hz / MIN_HZ).powf(t0);
        let high = MIN_HZ * (max_hz / MIN_HZ).powf(t1);
        *band = band_peak(samples, low, high, rate);
    }
    bands
}

fn shape_bands(
    magnitudes: &[f32; BAND_COUNT],
    envelope: &mut [f32; BAND_COUNT],
) -> [f32; BAND_COUNT] {
    let mut bands = [0.0; BAND_COUNT];
    for (index, ((band, magnitude), slot)) in bands
        .iter_mut()
        .zip(magnitudes)
        .zip(envelope.iter_mut())
        .enumerate()
    {
        *slot = if *magnitude >= *slot {
            *magnitude
        } else {
            (*slot * 0.93).max(*magnitude)
        };
        let relative = if *slot > BAND_NOISE {
            (*magnitude / *slot).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let absolute = scale_band(*magnitude, index);
        *band = (absolute * 0.40 + relative * 0.60).clamp(0.0, 1.0);
        if *magnitude <= BAND_NOISE {
            *band = 0.0;
        }
    }
    bands
}

fn band_peak(samples: &[f32], low: f32, high: f32, rate: f32) -> f32 {
    let step = (rate / samples.len() as f32).max(1.0);
    let mut peak = 0.0_f32;
    let mut freq = low;
    while freq <= high {
        peak = peak.max(goertzel(samples, freq, rate));
        freq += step;
    }
    peak.max(goertzel(samples, high, rate))
}

fn scale_band(magnitude: f32, index: usize) -> f32 {
    // Las bandas agudas suelen llegar más bajas; un poco de inclinación las iguala.
    let tilt = 1.0 + index as f32 * 0.18;
    let db = 20.0 * (magnitude * tilt).max(1e-6).log10();
    ((db - DB_FLOOR) / (DB_CEIL - DB_FLOOR)).clamp(0.0, 1.0)
}

fn goertzel(samples: &[f32], freq: f32, rate: f32) -> f32 {
    let omega = 2.0 * std::f32::consts::PI * freq / rate;
    let coeff = 2.0 * omega.cos();
    let mut s1 = 0.0;
    let mut s2 = 0.0;
    for (index, sample) in samples.iter().enumerate() {
        let window = 0.5
            - 0.5 * (2.0 * std::f32::consts::PI * index as f32 / (samples.len() - 1) as f32).cos();
        let s0 = sample * window + coeff * s1 - s2;
        s2 = s1;
        s1 = s0;
    }
    let power = s1 * s1 + s2 * s2 - coeff * s1 * s2;
    (power.max(0.0).sqrt()) / samples.len() as f32
}

fn quantized(bands: &[f32; BAND_COUNT]) -> [u8; BAND_COUNT] {
    let mut levels = [0; BAND_COUNT];
    for (level, band) in levels.iter_mut().zip(bands) {
        *level = (band * 100.0).round().clamp(0.0, 100.0) as u8;
    }
    levels
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine(freq: f32, rate: f32, len: usize) -> Vec<f32> {
        (0..len)
            .map(|index| (2.0 * std::f32::consts::PI * freq * index as f32 / rate).sin())
            .collect()
    }

    #[test]
    fn silence_stays_quiet() {
        let bands = band_levels(&vec![0.0; WINDOW], 48_000.0);
        assert!(bands.iter().all(|band| *band < 0.05));
    }

    #[test]
    fn tone_raises_nearby_bands() {
        let rate = 48_000.0;
        let bands = band_levels(&sine(110.0, rate, WINDOW), rate);
        let peak = bands
            .iter()
            .enumerate()
            .max_by(|left, right| left.1.total_cmp(right.1))
            .map(|(index, _)| index)
            .unwrap();
        assert!(
            peak <= 3,
            "el tono grave debería caer en las primeras bandas"
        );
        assert!(bands[peak] > 0.45);
    }

    #[test]
    fn high_tone_raises_treble_bands() {
        let rate = 48_000.0;
        let bands = band_levels(&sine(1_600.0, rate, WINDOW), rate);
        let peak = bands
            .iter()
            .enumerate()
            .max_by(|left, right| left.1.total_cmp(right.1))
            .map(|(index, _)| index)
            .unwrap();
        assert!(
            peak >= 8,
            "el tono agudo debería caer en las últimas bandas"
        );
        assert!(bands[peak] > 0.45);
    }

    #[test]
    fn mix_moves_most_bands() {
        let rate = 48_000.0;
        let mix: Vec<f32> = (0..WINDOW)
            .map(|index| {
                let t = index as f32 / rate;
                0.28 * (2.0 * std::f32::consts::PI * 110.0 * t).sin()
                    + 0.18 * (2.0 * std::f32::consts::PI * 420.0 * t).sin()
                    + 0.12 * (2.0 * std::f32::consts::PI * 980.0 * t).sin()
                    + 0.10 * (2.0 * std::f32::consts::PI * 1_700.0 * t).sin()
            })
            .collect();
        let bands = band_levels(&mix, rate);
        let active = bands.iter().filter(|band| **band > 0.18).count();
        assert!(
            active >= 4,
            "una mezcla grave/aguda debería mover varias bandas: {bands:?}"
        );
        assert!(bands[0] > 0.3);
        assert!(bands[BAND_COUNT - 1] > 0.18 || bands[BAND_COUNT - 2] > 0.18);
    }
}
