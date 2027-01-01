//! Proceso de Spotify Soloist y su API WebSocket local.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use anyhow::Context;
use futures_util::{SinkExt, StreamExt};
use notch_core::{HimnosItem, HimnosRepeat};
use serde_json::{Value, json};
use tokio::io::AsyncWriteExt;
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::Message;

use crate::covers;

pub const DEVICE_NAME: &str = "Himnos";
pub const KEY_PAGE: &str = "https://developer.spotify.com/dashboard/soloist";
pub const SPOTIFY_DOWNLOAD_PAGE: &str = "https://www.spotify.com/download/windows/";
const DOWNLOAD_URL: &str =
    "https://soloist-builds.spotifycdn.com/soloist_release_windows_x86_64.zip";
const EXECUTABLE: &str = "soloist.exe";
const EXPIRED: i32 = 10;
const START_TIMEOUT: Duration = Duration::from_secs(20);

static PROCESS: Mutex<Option<Child>> = Mutex::new(None);
static GATE: Gate = Gate::new();

fn process() -> MutexGuard<'static, Option<Child>> {
    PROCESS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Decide si Soloist puede arrancar.
struct Gate {
    suspended: AtomicBool,
    closed: AtomicBool,
}

impl Gate {
    const fn new() -> Self {
        Self {
            suspended: AtomicBool::new(false),
            closed: AtomicBool::new(false),
        }
    }

    fn suspend(&self) {
        self.suspended.store(true, Ordering::SeqCst);
    }

    fn resume(&self) {
        self.suspended.store(false, Ordering::SeqCst);
    }

    fn close(&self) {
        self.closed.store(true, Ordering::SeqCst);
    }

    fn is_open(&self) -> bool {
        !self.suspended.load(Ordering::SeqCst) && !self.closed.load(Ordering::SeqCst)
    }
}

/// Detiene el reproductor mientras Himnos esté desactivado.
pub fn suspend() {
    GATE.suspend();
    stop();
}

/// Permite volver a arrancar el reproductor al reactivar Himnos.
pub fn resume() {
    GATE.resume();
}

/// Detiene el reproductor de forma definitiva al cerrar la aplicación.
pub fn shutdown() {
    GATE.close();
    stop();
}

pub fn stop() {
    if let Some(mut child) = process().take() {
        let _ = child.kill();
        let _ = child.wait();
    }
}

/// PID de Spotify Soloist, si el proceso sigue en marcha.
pub fn pid() -> Option<u32> {
    process().as_ref().map(Child::id)
}

fn exit_code() -> Option<i32> {
    let mut guard = process();
    let status = guard.as_mut()?.try_wait().ok()??;
    *guard = None;
    Some(status.code().unwrap_or(1))
}

pub enum Output {
    Progress(&'static str),
    KeySaved,
    Connected,
    Event(Value),
    Stopped(String),
}

pub struct Launch {
    pub dir: PathBuf,
    pub key: Option<String>,
    pub volume: u8,
}

/// Instala, arranca y atiende a Soloist hasta que se cierre el canal de comandos.
pub async fn run(
    launch: Launch,
    mut commands: mpsc::UnboundedReceiver<Value>,
    output: impl Fn(Output),
) {
    let result = serve(launch, &mut commands, &output).await;
    stop();
    if let Err(error) = result {
        tracing::error!(error = %format!("{error:#}"), "Spotify Soloist se detuvo");
        output(Output::Stopped(error.to_string()));
    }
}

async fn serve(
    launch: Launch,
    commands: &mut mpsc::UnboundedReceiver<Value>,
    output: &impl Fn(Output),
) -> anyhow::Result<()> {
    let data = launch.dir.join("data");
    let cache = launch.dir.join("cache");
    fs::create_dir_all(&data).context("No se pudo crear la carpeta del reproductor.")?;
    let exe = launch.dir.join(EXECUTABLE);

    kill_orphan(&data).await;
    if !exe.exists() {
        output(Output::Progress("Descargando Spotify Soloist…"));
        install(&launch.dir).await?;
    }
    if let Some(key) = &launch.key {
        save_key(&exe, &data, key).await?;
        output(Output::KeySaved);
    }

    output(Output::Progress("Iniciando el reproductor…"));
    let mut updated = false;
    let port = loop {
        spawn(&exe, &data, &cache, launch.volume)?;
        match wait_for_port(&data).await {
            Ok(port) => break port,
            Err(StartError::Exited(EXPIRED)) if !updated => {
                updated = true;
                output(Output::Progress("Actualizando Spotify Soloist…"));
                install(&launch.dir).await?;
            }
            Err(StartError::Exited(code)) => {
                tracing::error!(code, "Spotify Soloist terminó al arrancar");
                anyhow::bail!("Spotify Soloist no pudo arrancar. Revisa la clave o reintenta.");
            }
            Err(StartError::Timeout) => {
                anyhow::bail!("Spotify Soloist tardó demasiado en arrancar.")
            }
        }
    };

    let (mut socket, _) = tokio_tungstenite::connect_async(format!("ws://127.0.0.1:{port}"))
        .await
        .context("No se pudo conectar con Spotify Soloist.")?;
    output(Output::Connected);

    loop {
        tokio::select! {
            command = commands.recv() => {
                let Some(command) = command else { return Ok(()) };
                socket
                    .send(Message::text(command.to_string()))
                    .await
                    .context("Se perdió la conexión con Spotify Soloist.")?;
            }
            message = socket.next() => match message {
                Some(Ok(Message::Text(text))) => {
                    if let Ok(event) = serde_json::from_str::<Value>(text.as_str()) {
                        output(Output::Event(event));
                    }
                }
                Some(Ok(Message::Close(_))) | Some(Err(_)) | None => {
                    anyhow::bail!("Spotify Soloist se cerró inesperadamente.");
                }
                Some(Ok(_)) => {}
            },
        }
    }
}

/// Abre la app de escritorio de Spotify, que puede vincular a Soloist.
/// `webbrowser` no sirve para esto: en Windows siempre entrega el enlace al navegador.
/// Devuelve `false` si la app no está instalada.
pub fn open_spotify_desktop() -> anyhow::Result<bool> {
    let roaming = std::env::var_os("APPDATA").map(PathBuf::from);
    let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
    let Some(exe) = find_spotify_desktop(roaming.as_deref(), local.as_deref()) else {
        return Ok(false);
    };
    let mut command = Command::new(&exe);
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    if let Some(dir) = exe.parent() {
        command.current_dir(dir);
    }
    command
        .spawn()
        .context("No se pudo abrir la app de Spotify.")?;
    Ok(true)
}

fn find_spotify_desktop(roaming: Option<&Path>, local: Option<&Path>) -> Option<PathBuf> {
    let classic = roaming.map(|dir| dir.join("Spotify").join("Spotify.exe"));
    let store = local.map(|dir| {
        dir.join("Microsoft")
            .join("WindowsApps")
            .join("Spotify.exe")
    });
    // El alias de Microsoft Store es un enlace que `exists` no siempre resuelve.
    [classic, store]
        .into_iter()
        .flatten()
        .find(|exe| fs::symlink_metadata(exe).is_ok())
}

pub fn valid_key(key: &str) -> bool {
    (1..=4096).contains(&key.len()) && key.bytes().all(|byte| byte.is_ascii_graphic())
}

async fn install(dir: &Path) -> anyhow::Result<()> {
    anyhow::ensure!(
        cfg!(all(windows, target_arch = "x86_64")),
        "Spotify Soloist solo está preparado para Windows x64."
    );
    let bytes = reqwest::Client::builder()
        .timeout(Duration::from_secs(180))
        .build()?
        .get(DOWNLOAD_URL)
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .context("No se pudo descargar Spotify Soloist.")?
        .bytes()
        .await
        .context("Se interrumpió la descarga de Spotify Soloist.")?;

    let archive = dir.join("soloist.zip");
    let staging = dir.join("staging");
    let _ = fs::remove_dir_all(&staging);
    fs::create_dir_all(&staging)?;
    fs::write(&archive, &bytes).context("No se pudo guardar Spotify Soloist.")?;

    let status = hidden_async(system_tool("tar.exe"))
        .arg("-xf")
        .arg(&archive)
        .arg("-C")
        .arg(&staging)
        .status()
        .await
        .context("No se pudo descomprimir Spotify Soloist.")?;
    let _ = fs::remove_file(&archive);
    anyhow::ensure!(
        status.success() && staging.join(EXECUTABLE).exists(),
        "El paquete de Spotify Soloist no es válido."
    );

    for entry in fs::read_dir(&staging)?.flatten() {
        let target = dir.join(entry.file_name());
        let _ = fs::remove_file(&target);
        fs::rename(entry.path(), target).context("No se pudo instalar Spotify Soloist.")?;
    }
    let _ = fs::remove_dir_all(&staging);
    Ok(())
}

async fn save_key(exe: &Path, data: &Path, key: &str) -> anyhow::Result<()> {
    let mut child = hidden_async(exe)
        .arg("setup-api-key")
        .arg("--data-dir")
        .arg(data)
        .stdin(Stdio::piped())
        .spawn()
        .context("No se pudo ejecutar Spotify Soloist.")?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(format!("{key}\n").as_bytes()).await?;
        stdin.shutdown().await?;
    }
    let status = tokio::time::timeout(START_TIMEOUT, child.wait())
        .await
        .context("Spotify Soloist no respondió al guardar la clave.")??;
    anyhow::ensure!(status.success(), "Spotify Soloist rechazó la clave.");
    Ok(())
}

fn spawn(exe: &Path, data: &Path, cache: &Path, volume: u8) -> anyhow::Result<()> {
    stop();
    let _ = fs::remove_file(data.join("ws.port"));
    let mut command = Command::new(exe);
    command
        .args(["--device-name", DEVICE_NAME, "--data-dir"])
        .arg(data)
        .arg("--cache-dir")
        .arg(cache)
        .args(["--cache-size", "500", "--ws", "127.0.0.1:0"])
        .args(["--initial-volume", &volume.min(100).to_string()])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    hide_window(&mut command);

    let mut guard = process();
    anyhow::ensure!(GATE.is_open(), "Himnos se está cerrando.");
    *guard = Some(
        command
            .spawn()
            .context("No se pudo ejecutar Spotify Soloist.")?,
    );
    Ok(())
}

enum StartError {
    Exited(i32),
    Timeout,
}

async fn wait_for_port(data: &Path) -> Result<u16, StartError> {
    let deadline = tokio::time::Instant::now() + START_TIMEOUT;
    while tokio::time::Instant::now() < deadline {
        if let Some(code) = exit_code() {
            return Err(StartError::Exited(code));
        }
        if let Some(port) = fs::read_to_string(data.join("ws.port"))
            .ok()
            .and_then(|raw| raw.trim().parse::<u16>().ok())
        {
            return Ok(port);
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    Err(StartError::Timeout)
}

/// Cierra un Soloist que haya quedado vivo tras un cierre forzado de Notch.
async fn kill_orphan(data: &Path) {
    let pid_file = data.join("soloist.pid");
    if let Some(pid) = fs::read_to_string(&pid_file)
        .ok()
        .and_then(|raw| raw.trim().parse::<u32>().ok())
    {
        let _ = hidden_async(system_tool("taskkill.exe"))
            .args(["/F", "/T", "/FI", &format!("PID eq {pid}")])
            .args(["/FI", &format!("IMAGENAME eq {EXECUTABLE}")])
            .status()
            .await;
        let _ = fs::remove_file(pid_file);
    }
}

fn system_tool(name: &str) -> PathBuf {
    std::env::var_os("SystemRoot")
        .map(|root| PathBuf::from(root).join("System32").join(name))
        .unwrap_or_else(|| PathBuf::from(name))
}

fn hidden_async(program: impl AsRef<Path>) -> tokio::process::Command {
    let mut command = Command::new(program.as_ref());
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    hide_window(&mut command);
    let mut command = tokio::process::Command::from(command);
    command.kill_on_drop(true);
    command
}

fn hide_window(command: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(not(windows))]
    let _ = command;
}

pub fn command(name: &str) -> Value {
    json!({ "type": "command", "command": name })
}

pub fn command_with(name: &str, field: &str, value: impl Into<Value>) -> Value {
    let mut message = command(name);
    message[field] = value.into();
    message
}

pub fn repeat_commands(repeat: HimnosRepeat) -> [Value; 2] {
    let track = |enabled: bool| command_with("set_repeat_track", "enabled", enabled);
    let context = |enabled: bool| command_with("set_repeat_context", "enabled", enabled);
    match repeat {
        HimnosRepeat::Off => [track(false), context(false)],
        HimnosRepeat::All => [track(false), context(true)],
        HimnosRepeat::One => [context(false), track(true)],
    }
}

pub fn parse_repeat(value: &Value) -> HimnosRepeat {
    match value.as_str() {
        Some("context") => HimnosRepeat::All,
        Some("track") => HimnosRepeat::One,
        _ => HimnosRepeat::Off,
    }
}

pub fn millis(value: &Value) -> u64 {
    value
        .as_u64()
        .or_else(|| value.as_f64().map(|number| number.max(0.0) as u64))
        .unwrap_or(0)
}

fn name_of(entity: &Value) -> &str {
    entity["decorations"]["identity"]["name"]
        .as_str()
        .unwrap_or_default()
}

fn cover_of(entity: &Value) -> Option<String> {
    let covers_list = entity["decorations"]["visual_identity"]["cover"].as_array()?;
    ["default", "large", "small", "xlarge"]
        .iter()
        .find_map(|size| covers_list.iter().find(|cover| cover["size"] == *size))
        .or_else(|| covers_list.first())
        .and_then(|cover| covers::key_for(cover["url"].as_str()?))
}

/// Traduce una entidad de Soloist a una canción.
pub fn parse_item(entity: &Value) -> Option<HimnosItem> {
    let uri = entity["uri"].as_str().filter(|uri| !uri.is_empty())?;
    let decorations = &entity["decorations"];
    let parent = &decorations["parent"]["entity"];
    let subtitle = decorations["creators"]
        .as_array()
        .map(|creators| {
            creators
                .iter()
                .map(|creator| name_of(creator.get("entity").unwrap_or(creator)))
                .filter(|name| !name.is_empty())
                .collect::<Vec<_>>()
                .join(", ")
        })
        .unwrap_or_default();
    Some(HimnosItem {
        uri: uri.to_owned(),
        title: name_of(entity).to_owned(),
        subtitle,
        album: name_of(parent).to_owned(),
        cover: cover_of(entity).or_else(|| cover_of(parent)),
        duration_ms: millis(&decorations["playback"]["duration_ms"]),
        ..HimnosItem::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_entities() {
        let entity = json!({
            "uri": "spotify:track:abc",
            "entity_type": "track",
            "decorations": {
                "identity": { "name": "Cuan grande es Él" },
                "visual_identity": { "cover": [
                    { "url": "https://i.scdn.co/image/small", "size": "small" },
                    { "url": "https://i.scdn.co/image/mid", "size": "default" }
                ]},
                "parent": { "entity": { "decorations": { "identity": { "name": "Himnario" } } } },
                "creators": [
                    { "entity": { "decorations": { "identity": { "name": "Coro" } } } },
                    { "entity": { "decorations": { "identity": { "name": "Solista" } } } }
                ],
                "playback": { "duration_ms": 210000 }
            }
        });
        let item = parse_item(&entity).unwrap();
        assert_eq!(item.title, "Cuan grande es Él");
        assert_eq!(item.subtitle, "Coro, Solista");
        assert_eq!(item.album, "Himnario");
        assert_eq!(item.cover, covers::key_for("https://i.scdn.co/image/mid"));
        assert_eq!(item.duration_ms, 210_000);
        assert!(parse_item(&json!({ "uri": "" })).is_none());
    }

    #[test]
    fn builds_commands_and_checks_keys() {
        let [first, second] = repeat_commands(HimnosRepeat::One);
        assert_eq!(first["command"], "set_repeat_context");
        assert_eq!(
            second,
            json!({ "type": "command", "command": "set_repeat_track", "enabled": true })
        );
        assert!(valid_key("abc-123"));
        assert!(!valid_key(""));
        assert!(!valid_key("a b"));
        assert!(!valid_key("a\nb"));
    }

    #[test]
    fn suspension_is_reversible_but_closing_is_final() {
        let gate = Gate::new();
        assert!(gate.is_open());
        gate.suspend();
        assert!(!gate.is_open());
        gate.resume();
        assert!(gate.is_open());
        gate.close();
        gate.resume();
        assert!(!gate.is_open());
    }

    #[test]
    fn finds_spotify_desktop() {
        let root = std::env::temp_dir().join(format!("notch-spotify-{}", std::process::id()));
        let roaming = root.join("roaming");
        let local = root.join("local");
        let find = || find_spotify_desktop(Some(&roaming), Some(&local));
        let create = |exe: &Path| {
            fs::create_dir_all(exe.parent().unwrap()).unwrap();
            fs::write(exe, b"").unwrap();
        };
        assert_eq!(find(), None);

        let store = local
            .join("Microsoft")
            .join("WindowsApps")
            .join("Spotify.exe");
        create(&store);
        assert_eq!(find(), Some(store));

        let classic = roaming.join("Spotify").join("Spotify.exe");
        create(&classic);
        assert_eq!(find(), Some(classic));
        fs::remove_dir_all(root).unwrap();
    }

    /// Descarga Soloist y comprueba el arranque con una clave ficticia.
    #[tokio::test]
    #[ignore = "requiere red"]
    async fn starts_real_soloist() {
        let dir = std::env::temp_dir().join("notch-soloist-test");
        let (commands, inbox) = mpsc::unbounded_channel();
        let (tx, mut rx) = mpsc::unbounded_channel();
        let task = tokio::spawn(run(
            Launch {
                dir: dir.clone(),
                key: Some("dummykey123".into()),
                volume: 30,
            },
            inbox,
            move |output| {
                let _ = tx.send(output);
            },
        ));
        loop {
            match rx.recv().await.unwrap() {
                Output::Event(event) => {
                    assert_eq!(event["type"], "auth_state");
                    assert_eq!(event["logged_in"], false);
                    break;
                }
                Output::Stopped(message) => panic!("{message}"),
                _ => {}
            }
        }
        drop(commands);
        task.await.unwrap();
        assert!(process().is_none());
        let _ = fs::remove_dir_all(dir);
    }
}
