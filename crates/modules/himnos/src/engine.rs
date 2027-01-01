use std::collections::{BTreeMap, HashSet};
use std::future::Future;
use std::time::Duration;

use anyhow::Context;
use notch_core::{
    Bus, Command, Event, HimnosAudio, HimnosAudioStatus, HimnosCommand, HimnosEvent, HimnosItem,
    HimnosItemKind, HimnosLibrary, HimnosLoad, HimnosPage, HimnosPlayer, HimnosSnapshot,
    HimnosView,
};
use rspotify::AuthCodePkceSpotify;
use serde_json::Value;
use tokio::sync::mpsc;
use tokio::task::{AbortHandle, JoinHandle};

use crate::catalog::{self, ApiError, Catalog, Loaded, Request};
use crate::config::{self, AppConfig};
use crate::nav::Nav;
use crate::player::{Action, Player, now_ms};
use crate::soloist::{self, Launch, Output};
use crate::{auth, store};

const SIGNED_OUT: &str = "Inicia sesión con Spotify.";
const SEARCH_DELAY: Duration = Duration::from_millis(350);
const PAIRING_GRACE: Duration = Duration::from_millis(2_500);
const MAX_RESTARTS: u32 = 2;
const TICK: Duration = Duration::from_millis(500);
const METER_TICK: Duration = Duration::from_millis(42);
/// Margen para guardar un token que se esté renovando antes de cancelar.
const REFRESH_GRACE: Duration = Duration::from_secs(1);

enum Internal {
    Library(Result<HimnosLibrary, ApiError>),
    Page {
        generation: u64,
        more: bool,
        result: Box<Result<Loaded, ApiError>>,
    },
    Liked(BTreeMap<String, bool>),
    LikeFailed {
        uri: String,
        liked: bool,
        error: ApiError,
    },
    Started {
        id: u64,
        ok: bool,
    },
    Audio {
        run: u64,
        output: Output,
    },
    PairingDue {
        run: u64,
    },
}

struct AudioRun {
    commands: mpsc::UnboundedSender<Value>,
    task: JoinHandle<()>,
}

struct Engine {
    events: Events,
    config: AppConfig,
    catalog: Option<Catalog>,
    login: Option<JoinHandle<anyhow::Result<AuthCodePkceSpotify>>>,
    internal: mpsc::UnboundedSender<(u64, Internal)>,
    session: u64,
    tasks: Vec<AbortHandle>,

    nav: Nav,
    request: Option<Request>,
    loaded: Loaded,
    generation: u64,
    page_task: Option<AbortHandle>,

    player: Player,
    published: HimnosPlayer,
    audio: Option<AudioRun>,
    audio_run: u64,
    audio_status: HimnosAudioStatus,
    restarts: u32,
    ticks: u64,
    meter: Option<notch_platform::AudioMeter>,
    meter_pid: Option<u32>,
}

/// Atiende a Himnos hasta que `cancelled` o `inbox` se cierren.
pub async fn run(
    bus: Bus,
    first: HimnosCommand,
    inbox: flume::Receiver<Command>,
    cancelled: &flume::Receiver<()>,
) {
    let (internal, mut results) = mpsc::unbounded_channel();
    let mut engine = Engine::new(bus, internal);
    if until_cancelled(engine.start(), cancelled, REFRESH_GRACE)
        .await
        .is_some()
    {
        engine.handle(first).await;
        engine.serve(&inbox, &mut results, cancelled).await;
    }
    engine.shutdown(&mut results).await;
}

/// Espera una tarea. Si se cancela, le da un margen y luego la abandona.
async fn until_cancelled<T>(
    task: impl Future<Output = T>,
    cancelled: &flume::Receiver<()>,
    grace: Duration,
) -> Option<T> {
    let mut task = std::pin::pin!(task);
    tokio::select! {
        biased;
        _ = cancelled.recv_async() => {
            let _ = tokio::time::timeout(grace, task).await;
            None
        }
        output = &mut task => Some(output),
    }
}

async fn wait_login(
    login: &mut Option<JoinHandle<anyhow::Result<AuthCodePkceSpotify>>>,
) -> anyhow::Result<AuthCodePkceSpotify> {
    match login {
        Some(handle) => handle
            .await
            .context("la tarea de inicio de sesión se interrumpió")?,
        None => std::future::pending().await,
    }
}

impl Engine {
    fn new(bus: Bus, internal: mpsc::UnboundedSender<(u64, Internal)>) -> Self {
        Self {
            events: Events {
                bus,
                snapshot: HimnosSnapshot::default(),
                muted: false,
            },
            config: AppConfig::default(),
            catalog: None,
            login: None,
            internal,
            session: 0,
            tasks: Vec::new(),
            nav: Nav::default(),
            request: None,
            loaded: Loaded::default(),
            generation: 0,
            page_task: None,
            player: Player::default(),
            published: HimnosPlayer::default(),
            audio: None,
            audio_run: 0,
            audio_status: HimnosAudioStatus::Off,
            restarts: 0,
            ticks: 0,
            meter: None,
            meter_pid: None,
        }
    }

    async fn serve(
        &mut self,
        inbox: &flume::Receiver<Command>,
        results: &mut mpsc::UnboundedReceiver<(u64, Internal)>,
        cancelled: &flume::Receiver<()>,
    ) {
        let mut ticker = tokio::time::interval(TICK);
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        let mut meter = tokio::time::interval(METER_TICK);
        meter.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            tokio::select! {
                biased;
                _ = cancelled.recv_async() => break,
                command = inbox.recv_async() => match command {
                    Ok(Command::Himnos(command)) => self.handle(command).await,
                    Ok(_) => {}
                    Err(_) => break,
                },
                result = wait_login(&mut self.login) => {
                    self.login = None;
                    self.finish_login(result);
                }
                Some((session, message)) = results.recv() => {
                    if session == self.session {
                        self.receive(message).await;
                    }
                }
                _ = ticker.tick() => self.tick(),
                _ = meter.tick() => self.publish_levels(),
            }
        }
    }

    /// Libera todo lo que Himnos tiene en marcha y conserva la sesión guardada.
    async fn shutdown(&mut self, results: &mut mpsc::UnboundedReceiver<(u64, Internal)>) {
        self.events.muted = true;
        self.cancel_login().await;
        if let Some(catalog) = self.catalog.take() {
            self.save_volume();
            catalog.settle(REFRESH_GRACE).await;
        }
        for task in self.tasks.drain(..) {
            task.abort();
        }
        self.stop_meter();
        self.stop_audio().await;
        // La clave de Soloist pudo guardarse justo antes del apagado.
        while let Ok((_, message)) = results.try_recv() {
            if matches!(
                message,
                Internal::Audio {
                    output: Output::KeySaved,
                    ..
                }
            ) {
                self.audio_output(Output::KeySaved);
            }
        }
    }

    async fn start(&mut self) {
        store::delete_obsolete();
        self.config = match config::load() {
            Ok(config) => config,
            Err(error) => {
                tracing::error!(error = %error, "no se pudo leer la configuración de Himnos");
                self.events.send(HimnosEvent::NeedsClientId);
                self.events.auth(
                    false,
                    false,
                    "No se pudo leer la configuración. Pega de nuevo el Client ID.",
                );
                return;
            }
        };

        if self.config.client_id.is_empty() {
            self.events.send(HimnosEvent::NeedsClientId);
            self.events
                .auth(false, false, "Pega el Client ID de Spotify para continuar.");
            return;
        }

        match restore_session(&self.config.client_id).await {
            Ok(Restored::Session(client)) => self.open_session(*client),
            Ok(Restored::MissingScopes) => self.events.auth(
                false,
                false,
                "Himnos necesita nuevos permisos. Inicia sesión de nuevo.",
            ),
            Err(error) => {
                tracing::warn!(error = %error, "no se pudo restaurar la sesión");
                self.events.auth(false, false, SIGNED_OUT);
            }
        }
    }

    fn spawn(
        &mut self,
        task: impl Future<Output = Option<Internal>> + Send + 'static,
    ) -> AbortHandle {
        let sender = self.internal.clone();
        let session = self.session;
        let handle = tokio::spawn(async move {
            if let Some(message) = task.await {
                let _ = sender.send((session, message));
            }
        })
        .abort_handle();
        self.tasks.retain(|task| !task.is_finished());
        self.tasks.push(handle.clone());
        handle
    }

    fn open_session(&mut self, client: AuthCodePkceSpotify) {
        self.session += 1;
        self.catalog = Some(Catalog::new(client));
        self.player = Player::new(self.config.volume);
        self.events.auth(true, false, "");
        self.publish_nav();
        self.publish_player();
        self.load_library();
        self.load_page(Duration::ZERO);
        self.restarts = 0;
        if self.config.audio_configured {
            self.start_audio(None);
        } else {
            self.set_audio(HimnosAudioStatus::NeedsKey, "");
        }
    }

    async fn close_session(&mut self, message: &str) {
        self.session += 1;
        if let Some(catalog) = self.catalog.take() {
            catalog.close();
        }
        for task in self.tasks.drain(..) {
            task.abort();
        }
        self.stop_audio().await;
        self.audio_status = HimnosAudioStatus::Off;
        self.nav = Nav::default();
        self.request = None;
        self.loaded = Loaded::default();
        self.player = Player::default();
        self.published = HimnosPlayer::default();
        if let Err(error) = store::delete_token() {
            tracing::warn!(error = %error, "no se pudo borrar el token");
        }
        self.events
            .send(HimnosEvent::State(Box::new(HimnosSnapshot {
                ready: true,
                message: message.to_owned(),
                ..HimnosSnapshot::default()
            })));
    }

    async fn handle(&mut self, command: HimnosCommand) {
        if let Err(error) = self.dispatch(command).await {
            tracing::error!(error = %format!("{error:#}"), "falló un comando de Himnos");
            self.events.error(error.to_string());
        }
    }

    async fn dispatch(&mut self, command: HimnosCommand) -> anyhow::Result<()> {
        match command {
            HimnosCommand::Sync => {
                self.events.sync();
                return Ok(());
            }
            HimnosCommand::SetClientId { client_id } => {
                return self.set_client_id(&client_id).await;
            }
            HimnosCommand::Login => {
                self.start_login().await;
                return Ok(());
            }
            HimnosCommand::DismissMessage => {
                self.events.error("");
                return Ok(());
            }
            _ => {}
        }
        let catalog = self
            .catalog
            .clone()
            .context("Inicia sesión para continuar.")?;

        let now = now_ms();
        match command {
            HimnosCommand::Logout => self.close_session(SIGNED_OUT).await,
            HimnosCommand::ToggleEnlarged => {
                self.nav.state.enlarged = !self.nav.state.enlarged;
                self.publish_nav();
            }
            HimnosCommand::ToggleQueue => {
                self.nav.state.queue_open = !self.nav.state.queue_open;
                self.publish_nav();
            }

            HimnosCommand::SetAudioKey { key } => {
                let key = key.trim().to_owned();
                anyhow::ensure!(
                    soloist::valid_key(&key),
                    "La clave de Soloist no es válida."
                );
                self.stop_audio().await;
                self.restarts = 0;
                self.start_audio(Some(key));
            }
            HimnosCommand::RetryAudio => {
                self.stop_audio().await;
                self.restarts = 0;
                if self.config.audio_configured {
                    self.start_audio(None);
                } else {
                    self.set_audio(HimnosAudioStatus::NeedsKey, "");
                }
            }
            HimnosCommand::OpenAudioKeyPage => open(soloist::KEY_PAGE)?,
            HimnosCommand::OpenSpotifyApp => {
                // El reproductor web no detecta dispositivos sin vincular.
                if !soloist::open_spotify_desktop()? {
                    open(soloist::SPOTIFY_DOWNLOAD_PAGE)?;
                }
            }
            HimnosCommand::OpenInSpotify { uri } => {
                open(&catalog::web_url(&uri).context("El enlace de Spotify no es válido.")?)?;
            }

            HimnosCommand::Navigate { view } => {
                if self.nav.go(view) {
                    self.moved();
                }
            }
            HimnosCommand::Back => {
                if self.nav.back() {
                    self.moved();
                }
            }
            HimnosCommand::Forward => {
                if self.nav.forward() {
                    self.moved();
                }
            }
            HimnosCommand::Search { query } => {
                let query: String = query.chars().take(120).collect();
                if query != self.nav.state.query {
                    self.nav.state.query = query;
                    if !self.nav.state.query.trim().is_empty() {
                        self.nav.go(HimnosView::Search);
                    }
                    self.publish_nav();
                    if self.nav.state.view == HimnosView::Search {
                        self.load_page(SEARCH_DELAY);
                    }
                }
            }
            HimnosCommand::SetFilter { filter } => {
                self.nav.state.filter = filter;
                self.moved();
            }
            HimnosCommand::Reload => {
                catalog.clear_cache();
                self.load_library();
                self.load_page(Duration::ZERO);
            }
            HimnosCommand::LoadMore => self.load_more(catalog),
            HimnosCommand::SetLiked { uri, liked } => {
                self.events.send(HimnosEvent::LikedChanged {
                    liked: BTreeMap::from([(uri.clone(), liked)]),
                });
                self.spawn(async move {
                    let error = catalog.set_liked(&uri, liked).await.err()?;
                    Some(Internal::LikeFailed { uri, liked, error })
                });
            }

            HimnosCommand::SetVolume { volume } => {
                let actions = self.player.set_volume(volume);
                self.apply(actions);
            }
            other => {
                anyhow::ensure!(
                    self.audio_status == HimnosAudioStatus::Ready,
                    "Conecta el reproductor para escuchar música."
                );
                let actions = match other {
                    HimnosCommand::PlaySection { section, index } => {
                        let (items, index) = self.section_tracks(&section, index)?;
                        let context = match &self.nav.state.view {
                            HimnosView::Collection { uri } => Some(uri.clone()),
                            _ => None,
                        };
                        self.player.play_list(items, index, context, now)
                    }
                    HimnosCommand::PlayUri { uri } => {
                        let (kind, _) = catalog::parse_uri(&uri)
                            .context("Ese contenido no se puede reproducir.")?;
                        if kind == HimnosItemKind::Track {
                            let item = self.player.known(&uri).unwrap_or(HimnosItem {
                                uri,
                                ..HimnosItem::default()
                            });
                            self.player.play_list(vec![item], 0, None, now)
                        } else {
                            self.player.play_uri(&uri, now)
                        }
                    }
                    HimnosCommand::TogglePlay => self.player.toggle(now),
                    HimnosCommand::Next => self.player.next(now),
                    HimnosCommand::Previous => self.player.previous(now),
                    HimnosCommand::Seek { position_ms } => self.player.seek(position_ms, now),
                    HimnosCommand::ToggleMute => self.player.toggle_mute(),
                    HimnosCommand::ToggleShuffle => self.player.toggle_shuffle(),
                    HimnosCommand::CycleRepeat => self.player.cycle_repeat(),
                    HimnosCommand::Enqueue { uri } => {
                        let item = self
                            .player
                            .known(&uri)
                            .context("No se encontró esa canción.")?;
                        self.player.enqueue(item, now)
                    }
                    HimnosCommand::PlayQueued { index } => self.player.play_queued(index, now),
                    _ => Vec::new(),
                };
                self.apply(actions);
            }
        }
        Ok(())
    }

    fn section_tracks(&self, id: &str, index: usize) -> anyhow::Result<(Vec<HimnosItem>, usize)> {
        let section = self
            .loaded
            .page
            .sections
            .iter()
            .find(|section| section.id == id)
            .context("Esa lista ya no está disponible.")?;
        let is_track = |item: &&HimnosItem| item.kind == HimnosItemKind::Track;
        let start = section.items.iter().take(index).filter(is_track).count();
        let items = section.items.iter().filter(is_track).cloned().collect();
        Ok((items, start))
    }

    async fn set_client_id(&mut self, value: &str) -> anyhow::Result<()> {
        let value = value.trim();
        anyhow::ensure!(!value.is_empty(), "El Client ID está vacío.");
        config::update(|config| value.clone_into(&mut config.client_id))?;
        self.cancel_login().await;
        value.clone_into(&mut self.config.client_id);
        self.events.send(HimnosEvent::ClientIdReady);
        self.events.auth(
            false,
            false,
            "Client ID guardado. Ya puedes iniciar sesión.",
        );
        Ok(())
    }

    async fn start_login(&mut self) {
        if self.catalog.is_some() {
            self.events.sync();
            return;
        }
        if self.config.client_id.is_empty() {
            self.events.send(HimnosEvent::NeedsClientId);
            self.events.error("Falta el Client ID de Spotify.");
            return;
        }

        self.cancel_login().await;
        self.events
            .auth(false, true, "Autoriza Himnos en el navegador.");
        let client_id = self.config.client_id.clone();
        self.login = Some(tokio::spawn(async move {
            let mut client = auth::build_client(&client_id);
            let token = auth::login(&mut client).await?;
            store::save_token(&token)?;
            Ok(client)
        }));
    }

    async fn cancel_login(&mut self) {
        if let Some(handle) = self.login.take() {
            handle.abort();
            // Espera a que la tarea suelte el puerto del callback.
            let _ = handle.await;
        }
    }

    fn finish_login(&mut self, result: anyhow::Result<AuthCodePkceSpotify>) {
        let success = result.is_ok();
        match result {
            Ok(client) => self.open_session(client),
            Err(error) => {
                tracing::error!(error = %format!("{error:#}"), "falló el inicio de sesión");
                self.events.auth(false, false, &error.to_string());
            }
        }
        self.events.send(HimnosEvent::LoginFinished { success });
    }

    // Catálogo

    fn publish_nav(&mut self) {
        let nav = self.nav.snapshot();
        self.events.send(HimnosEvent::NavChanged { nav });
    }

    fn moved(&mut self) {
        self.publish_nav();
        self.load_page(Duration::ZERO);
    }

    fn load_library(&mut self) {
        let Some(catalog) = self.catalog.clone() else {
            return;
        };
        let mut library = self.events.snapshot.library.clone();
        library.load = HimnosLoad::Loading;
        self.events.send(HimnosEvent::LibraryChanged { library });
        self.spawn(async move { Some(Internal::Library(catalog.library().await)) });
    }

    fn load_page(&mut self, delay: Duration) {
        let Some(catalog) = self.catalog.clone() else {
            return;
        };
        if let Some(task) = self.page_task.take() {
            task.abort();
        }
        self.generation += 1;
        let state = &self.nav.state;
        let request = Request::new(state.view.clone(), &state.query, state.filter);
        self.request = Some(request.clone());

        if let Some(cached) = catalog.cached(&request) {
            self.show_page(cached);
            return;
        }
        self.show_page(Loaded {
            page: HimnosPage {
                load: HimnosLoad::Loading,
                ..HimnosPage::default()
            },
            next: None,
        });
        let generation = self.generation;
        self.page_task = Some(self.spawn(async move {
            tokio::time::sleep(delay).await;
            let result = Box::new(catalog.load(&request, 0).await);
            Some(Internal::Page {
                generation,
                more: false,
                result,
            })
        }));
    }

    fn load_more(&mut self, catalog: Catalog) {
        let (Some(request), Some(offset)) = (self.request.clone(), self.loaded.next) else {
            return;
        };
        if self.loaded.page.loading_more {
            return;
        }
        self.loaded.page.loading_more = true;
        self.publish_page();
        let generation = self.generation;
        self.page_task = Some(self.spawn(async move {
            let result = Box::new(catalog.load(&request, offset).await);
            Some(Internal::Page {
                generation,
                more: true,
                result,
            })
        }));
    }

    fn show_page(&mut self, loaded: Loaded) {
        self.loaded = loaded;
        self.publish_page();
        let tracks: Vec<HimnosItem> = self
            .loaded
            .page
            .sections
            .iter()
            .flat_map(|section| &section.items)
            .filter(|item| item.kind == HimnosItemKind::Track)
            .cloned()
            .collect();
        self.player.remember(&tracks);
        let uris: Vec<String> = tracks.into_iter().map(|item| item.uri).collect();
        if self.nav.state.view == HimnosView::Liked {
            if !uris.is_empty() {
                let liked = uris.into_iter().map(|uri| (uri, true)).collect();
                self.events.send(HimnosEvent::LikedChanged { liked });
            }
        } else {
            self.check_liked(uris);
        }
    }

    fn publish_page(&mut self) {
        self.events.send(HimnosEvent::PageChanged {
            page: Box::new(self.loaded.page.clone()),
        });
    }

    fn check_liked(&mut self, uris: Vec<String>) {
        let Some(catalog) = self.catalog.clone() else {
            return;
        };
        let mut seen = HashSet::new();
        let unknown: Vec<String> = uris
            .into_iter()
            .filter(|uri| {
                uri.starts_with("spotify:track:")
                    && !self.events.snapshot.liked.contains_key(uri)
                    && seen.insert(uri.clone())
            })
            .collect();
        if unknown.is_empty() {
            return;
        }
        self.spawn(async move {
            match catalog.contains(&unknown).await {
                Ok(liked) => Some(Internal::Liked(liked)),
                Err(error) => {
                    tracing::warn!(error = %error, "no se pudo consultar Me gusta");
                    None
                }
            }
        });
    }

    async fn receive(&mut self, message: Internal) {
        match message {
            Internal::Library(Ok(library)) => {
                self.events.send(HimnosEvent::LibraryChanged { library });
            }
            Internal::Library(Err(ApiError::Unauthorized)) => {
                self.close_session(&ApiError::Unauthorized.to_string())
                    .await;
            }
            Internal::Library(Err(_)) => {
                let mut library = self.events.snapshot.library.clone();
                library.load = HimnosLoad::Failed;
                self.events.send(HimnosEvent::LibraryChanged { library });
            }
            Internal::Page {
                result,
                generation,
                more,
            } => {
                if matches!(*result, Err(ApiError::Unauthorized)) {
                    self.close_session(&ApiError::Unauthorized.to_string())
                        .await;
                    return;
                }
                if generation != self.generation {
                    return;
                }
                self.page_task = None;
                match *result {
                    Ok(loaded) => {
                        let loaded = if more {
                            let mut merged = std::mem::take(&mut self.loaded);
                            catalog::append(&mut merged, loaded);
                            merged
                        } else {
                            loaded
                        };
                        if loaded.page.error.is_empty()
                            && let (Some(catalog), Some(request)) = (&self.catalog, &self.request)
                        {
                            catalog.remember(request.clone(), loaded.clone());
                        }
                        self.show_page(loaded);
                    }
                    Err(error) if more => {
                        self.loaded.page.loading_more = false;
                        self.publish_page();
                        self.events.error(error.to_string());
                    }
                    Err(error) => self.show_page(Loaded {
                        page: HimnosPage {
                            load: HimnosLoad::Failed,
                            error: error.to_string(),
                            ..HimnosPage::default()
                        },
                        next: None,
                    }),
                }
            }
            Internal::Liked(liked) => self.events.send(HimnosEvent::LikedChanged { liked }),
            Internal::LikeFailed { uri, liked, error } => {
                self.events.send(HimnosEvent::LikedChanged {
                    liked: BTreeMap::from([(uri, !liked)]),
                });
                self.events.error(error.to_string());
            }
            Internal::Started { id, ok } => {
                let actions = self.player.started(id, ok, now_ms());
                self.apply(actions);
            }
            Internal::Audio { run, output } if run == self.audio_run => {
                self.audio_output(output);
            }
            Internal::PairingDue { run }
                if run == self.audio_run && self.audio_status == HimnosAudioStatus::Starting =>
            {
                self.set_audio(HimnosAudioStatus::NeedsPairing, "");
            }
            Internal::Audio { .. } | Internal::PairingDue { .. } => {}
        }
    }

    // Audio

    fn set_audio(&mut self, status: HimnosAudioStatus, message: &str) {
        self.audio_status = status;
        self.events.send(HimnosEvent::AudioChanged {
            audio: HimnosAudio {
                status,
                message: message.to_owned(),
                device: soloist::DEVICE_NAME.to_owned(),
            },
        });
    }

    fn start_audio(&mut self, key: Option<String>) {
        let dir = match config::audio_dir() {
            Ok(dir) => dir,
            Err(error) => {
                self.set_audio(HimnosAudioStatus::Failed, &error.to_string());
                return;
            }
        };
        self.audio_run += 1;
        let (run, session, sender) = (self.audio_run, self.session, self.internal.clone());
        let (commands, inbox) = mpsc::unbounded_channel();
        let launch = Launch {
            dir,
            key,
            volume: self.player.volume(),
        };
        self.set_audio(HimnosAudioStatus::Starting, "Preparando el reproductor…");
        let task = tokio::spawn(soloist::run(launch, inbox, move |output| {
            let _ = sender.send((session, Internal::Audio { run, output }));
        }));
        self.audio = Some(AudioRun { commands, task });
    }

    async fn stop_audio(&mut self) {
        self.audio_run += 1;
        if let Some(AudioRun { commands, mut task }) = self.audio.take() {
            drop(commands);
            if tokio::time::timeout(Duration::from_secs(2), &mut task)
                .await
                .is_err()
            {
                task.abort();
                let _ = task.await;
            }
            soloist::stop();
        }
        self.player.disconnected();
        self.publish_player();
    }

    fn audio_output(&mut self, output: Output) {
        match output {
            Output::Progress(message) => self.set_audio(HimnosAudioStatus::Starting, message),
            Output::KeySaved => {
                self.config.audio_configured = true;
                if let Err(error) = config::update(|config| config.audio_configured = true) {
                    tracing::warn!(error = %error, "no se pudo guardar la configuración");
                }
            }
            Output::Connected => {}
            Output::Event(event) => {
                if event["type"] == "auth_state" {
                    self.audio_auth(event["logged_in"].as_bool().unwrap_or(false));
                }
                let actions = self.player.handle(&event, now_ms());
                self.apply(actions);
            }
            Output::Stopped(message) => {
                self.audio = None;
                let was_ready = self.audio_status == HimnosAudioStatus::Ready;
                self.player.disconnected();
                self.publish_player();
                if (was_ready || self.restarts > 0) && self.restarts < MAX_RESTARTS {
                    self.restarts += 1;
                    self.start_audio(None);
                } else {
                    self.set_audio(HimnosAudioStatus::Failed, &message);
                }
            }
        }
    }

    fn audio_auth(&mut self, logged_in: bool) {
        if logged_in {
            let paired = self.audio_status == HimnosAudioStatus::NeedsPairing;
            self.restarts = 0;
            self.set_audio(HimnosAudioStatus::Ready, "");
            if paired {
                self.events.send(HimnosEvent::AudioPaired);
            }
            if let Some(audio) = &self.audio {
                let _ = audio
                    .commands
                    .send(soloist::command_with("get_queue", "limit", 50));
            }
        } else if self.audio_status == HimnosAudioStatus::Starting {
            // Soloist puede tardar un instante en restaurar su sesión.
            let run = self.audio_run;
            self.spawn(async move {
                tokio::time::sleep(PAIRING_GRACE).await;
                Some(Internal::PairingDue { run })
            });
        } else {
            self.player.disconnected();
            self.set_audio(HimnosAudioStatus::NeedsPairing, "");
        }
    }

    fn apply(&mut self, actions: Vec<Action>) {
        for action in actions {
            match action {
                Action::Send(message) => {
                    if let Some(audio) = &self.audio {
                        let _ = audio.commands.send(message);
                    }
                }
                Action::Start { id, body } => {
                    if let Some(catalog) = self.catalog.clone() {
                        self.spawn(async move {
                            let result = catalog.start_playback(soloist::DEVICE_NAME, &body).await;
                            if let Err(error) = &result {
                                tracing::warn!(error = %error, "se usará la cola local");
                            }
                            Some(Internal::Started {
                                id,
                                ok: result.is_ok(),
                            })
                        });
                    }
                }
                Action::Error(message) => self.events.error(message),
            }
        }
        self.publish_player();
    }

    fn publish_player(&mut self) {
        let snapshot = self.player.snapshot(now_ms());
        let before = self.player_track();
        let current = self.player.track_uri().map(str::to_owned);
        self.published = snapshot.clone();
        self.events.send(HimnosEvent::PlayerChanged {
            player: Box::new(snapshot),
        });
        if current != before
            && let Some(uri) = current
        {
            self.check_liked(vec![uri]);
        }
        self.sync_meter();
    }

    fn sync_meter(&mut self) {
        if self.published.playing {
            let pid = soloist::pid();
            if self.meter.is_none() || self.meter_pid != pid {
                self.meter = Some(notch_platform::AudioMeter::start(pid));
                self.meter_pid = pid;
            }
        } else {
            self.stop_meter();
        }
    }

    fn stop_meter(&mut self) {
        if self.meter.take().is_some() {
            self.meter_pid = None;
            self.events.send(HimnosEvent::Levels {
                bands: vec![0; notch_platform::BAND_COUNT],
            });
        }
    }

    fn publish_levels(&mut self) {
        let Some(meter) = &self.meter else {
            return;
        };
        self.events.send(HimnosEvent::Levels {
            bands: meter.levels().to_vec(),
        });
    }

    fn player_track(&self) -> Option<String> {
        self.published.track.as_ref().map(|track| track.uri.clone())
    }

    fn tick(&mut self) {
        if self.catalog.is_none() {
            return;
        }
        self.ticks += 1;
        let now = now_ms();
        if self.player.is_busy() {
            let actions = self.player.tick(now);
            if !actions.is_empty() {
                self.apply(actions);
            } else if self.ticks.is_multiple_of(2) && self.published.playing {
                self.events.send(HimnosEvent::Progress {
                    position_ms: self.player.position(now),
                });
            }
        }
        if self.ticks.is_multiple_of(4) {
            self.save_volume();
        }
    }

    fn save_volume(&mut self) {
        let volume = self.player.volume();
        if volume != self.config.volume {
            self.config.volume = volume;
            if let Err(error) = config::update(|config| config.volume = volume) {
                tracing::warn!(error = %error, "no se pudo guardar el volumen");
            }
        }
    }
}

fn open(url: &str) -> anyhow::Result<()> {
    webbrowser::open(url).context("No se pudo abrir el enlace.")
}

enum Restored {
    Session(Box<AuthCodePkceSpotify>),
    MissingScopes,
}

async fn restore_session(client_id: &str) -> anyhow::Result<Restored> {
    let token = store::load_token()?.context("no hay un token guardado")?;
    if !auth::has_required_scopes(&token) {
        return Ok(Restored::MissingScopes);
    }
    let client = auth::restore_client(client_id, token);
    let token = auth::ensure_fresh(&client).await?;
    store::save_token(&token)?;
    if token
        .refresh_token
        .as_ref()
        .is_none_or(|value| value.is_empty())
    {
        tracing::warn!(
            "la sesión de Spotify no tiene refresh token; habrá que iniciar sesión otra vez"
        );
    }
    Ok(Restored::Session(Box::new(client)))
}

/// Publica eventos y mantiene el estado que se reenvía al sincronizar.
struct Events {
    bus: Bus,
    snapshot: HimnosSnapshot,
    /// Durante el apagado ya nadie espera eventos.
    muted: bool,
}

impl Events {
    fn send(&mut self, event: HimnosEvent) {
        self.snapshot.apply(&event);
        self.publish(event);
    }

    fn sync(&self) {
        self.publish(HimnosEvent::State(Box::new(self.snapshot.clone())));
    }

    fn publish(&self, event: HimnosEvent) {
        if !self.muted
            && let Err(error) = self.bus.send_event(Event::Himnos(event))
        {
            tracing::error!(error = %error, "no se pudo publicar un evento de Himnos");
        }
    }

    fn auth(&mut self, logged_in: bool, login_pending: bool, message: &str) {
        self.send(HimnosEvent::AuthChanged {
            logged_in,
            login_pending,
            message: message.to_owned(),
        });
    }

    fn error(&mut self, message: impl Into<String>) {
        self.send(HimnosEvent::Error {
            message: message.into(),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sync_replays_latest_state() {
        let (bus, receivers) = Bus::new();
        let mut events = Events {
            bus,
            snapshot: HimnosSnapshot::default(),
            muted: false,
        };
        events.auth(true, false, "ok");
        events.send(HimnosEvent::Progress { position_ms: 1500 });
        events.sync();

        let mut expected = HimnosSnapshot {
            ready: true,
            logged_in: true,
            message: "ok".into(),
            ..HimnosSnapshot::default()
        };
        expected.player.position_ms = 1500;
        let last = receivers.events.drain().last().unwrap();
        assert_eq!(last, Event::Himnos(HimnosEvent::State(Box::new(expected))));
    }

    #[tokio::test]
    async fn cancelling_abandons_a_stuck_start() {
        let (cancel, cancelled) = flume::bounded::<()>(0);
        let grace = Duration::from_millis(10);
        assert_eq!(
            until_cancelled(async { 7 }, &cancelled, grace).await,
            Some(7)
        );

        drop(cancel);
        let stuck = std::future::pending::<()>();
        assert_eq!(until_cancelled(stuck, &cancelled, grace).await, None);

        // Una renovación que termina dentro del margen alcanza a guardarse.
        let mut saved = false;
        let refresh = async { saved = true };
        assert_eq!(until_cancelled(refresh, &cancelled, grace).await, None);
        assert!(saved);
    }

    #[tokio::test]
    async fn shutdown_cancels_work_silently() {
        let (bus, receivers) = Bus::new();
        let (internal, mut results) = mpsc::unbounded_channel();
        let mut engine = Engine::new(bus, internal);
        engine.catalog = Some(Catalog::new(auth::build_client("prueba")));
        engine.player = Player::new(engine.config.volume);
        let login = tokio::spawn(std::future::pending());
        let login_task = login.abort_handle();
        engine.login = Some(login);
        let task = engine.spawn(std::future::pending());

        let (_sender, inbox) = flume::unbounded();
        let (cancel, cancelled) = flume::bounded::<()>(0);
        drop(cancel);
        engine.serve(&inbox, &mut results, &cancelled).await;
        engine.shutdown(&mut results).await;

        assert!(login_task.is_finished());
        assert!(engine.catalog.is_none());
        tokio::task::yield_now().await;
        assert!(task.is_finished());
        assert!(receivers.events.is_empty());
    }
}
