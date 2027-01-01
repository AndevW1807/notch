//! Consultas a la Web API de Spotify, con caché y respeto del límite de peticiones.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt;
use std::future::Future;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use notch_core::{
    HimnosFilter, HimnosItem, HimnosItemKind, HimnosLibrary, HimnosLoad, HimnosPage, HimnosProfile,
    HimnosSection, HimnosView,
};
use rspotify::http::{HttpError, Query};
use rspotify::model::{LibraryId, TrackId};
use rspotify::{AuthCodePkceSpotify, ClientError, prelude::*};
use serde_json::{Value, json};

use crate::{auth, covers, store};

const PAGE_SIZE: u32 = 50;
/// Máximo por página que Spotify permite en `/search`.
const SEARCH_SIZE: u32 = 10;
const LIKE_BATCH: usize = 40;
const CACHE_TTL: Duration = Duration::from_secs(300);
const MAX_CACHED: usize = 60;
const MAX_WAIT: Duration = Duration::from_secs(10);
const DEFAULT_RETRY: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ApiError {
    Unauthorized,
    Forbidden,
    NotFound,
    RateLimited(Duration),
    Other(String),
}

impl fmt::Display for ApiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unauthorized => {
                f.write_str("Tu sesión de Spotify caducó. Inicia sesión de nuevo.")
            }
            Self::Forbidden => f.write_str("Spotify no permite acceder a este contenido."),
            Self::NotFound => f.write_str("Spotify no encontró este contenido."),
            Self::RateLimited(wait) => {
                let seconds = wait.as_secs().max(1);
                if seconds > 90 {
                    write!(
                        f,
                        "Spotify limitó las consultas. Inténtalo en {} min.",
                        seconds.div_ceil(60)
                    )
                } else {
                    write!(f, "Spotify limitó las consultas. Inténtalo en {seconds} s.")
                }
            }
            Self::Other(message) => f.write_str(message),
        }
    }
}

impl std::error::Error for ApiError {}

impl From<ClientError> for ApiError {
    fn from(error: ClientError) -> Self {
        match &error {
            ClientError::Http(http) => match http.as_ref() {
                HttpError::StatusCode(response) => {
                    let status = response.status().as_u16();
                    tracing::warn!(status, "Spotify rechazó una consulta");
                    let retry = response
                        .headers()
                        .get("retry-after")
                        .and_then(|value| value.to_str().ok());
                    from_status(status, retry)
                }
                HttpError::Client(_) => Self::Other("No hay conexión con Spotify.".into()),
            },
            ClientError::InvalidToken => Self::Unauthorized,
            _ => {
                tracing::warn!(error = %error, "respuesta inesperada de Spotify");
                unexpected()
            }
        }
    }
}

fn unexpected() -> ApiError {
    ApiError::Other("Spotify devolvió una respuesta inesperada.".into())
}

fn from_status(status: u16, retry_after: Option<&str>) -> ApiError {
    match status {
        401 => ApiError::Unauthorized,
        403 => ApiError::Forbidden,
        404 => ApiError::NotFound,
        429 => ApiError::RateLimited(
            retry_after
                .and_then(|value| value.trim().parse().ok())
                .map_or(DEFAULT_RETRY, Duration::from_secs),
        ),
        _ => ApiError::Other(format!("Spotify respondió con un error ({status}).")),
    }
}

/// Separa `spotify:<tipo>:<id>` y valida el identificador.
pub fn parse_uri(uri: &str) -> Option<(HimnosItemKind, &str)> {
    let mut parts = uri.split(':');
    let (Some("spotify"), Some(kind), Some(id), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return None;
    };
    if id.is_empty() || id.len() > 64 || !id.bytes().all(|byte| byte.is_ascii_alphanumeric()) {
        return None;
    }
    let kind = match kind {
        "track" => HimnosItemKind::Track,
        "album" => HimnosItemKind::Album,
        "playlist" => HimnosItemKind::Playlist,
        _ => return None,
    };
    Some((kind, id))
}

pub fn web_url(uri: &str) -> Option<String> {
    let (kind, id) = parse_uri(uri)?;
    let kind = match kind {
        HimnosItemKind::Track => "track",
        HimnosItemKind::Album => "album",
        HimnosItemKind::Playlist => "playlist",
    };
    Some(format!("https://open.spotify.com/{kind}/{id}"))
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Request {
    pub view: HimnosView,
    pub query: String,
    pub filter: HimnosFilter,
}

impl Request {
    /// Descarta los campos que no afectan a la vista, para aprovechar la caché.
    pub fn new(view: HimnosView, query: &str, filter: HimnosFilter) -> Self {
        Self {
            query: if view == HimnosView::Search {
                query.trim().to_owned()
            } else {
                String::new()
            },
            filter: if matches!(view, HimnosView::Home | HimnosView::Section { .. }) {
                filter
            } else {
                HimnosFilter::All
            },
            view,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct Loaded {
    pub page: HimnosPage,
    pub next: Option<u32>,
}

#[derive(Clone)]
pub struct Catalog {
    inner: Arc<Inner>,
}

struct Inner {
    client: AuthCodePkceSpotify,
    refresh: tokio::sync::Mutex<()>,
    closed: AtomicBool,
    blocked_until: Mutex<Option<Instant>>,
    cache: Mutex<HashMap<Request, (Instant, Loaded)>>,
    user: Mutex<Option<(String, HimnosProfile)>>,
    device: Mutex<Option<String>>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Catalog {
    pub fn new(client: AuthCodePkceSpotify) -> Self {
        Self {
            inner: Arc::new(Inner {
                client,
                refresh: tokio::sync::Mutex::new(()),
                closed: AtomicBool::new(false),
                blocked_until: Mutex::default(),
                cache: Mutex::default(),
                user: Mutex::default(),
                device: Mutex::default(),
            }),
        }
    }

    /// Impide que una consulta en curso vuelva a guardar el token tras cerrar sesión.
    pub fn close(&self) {
        self.inner.closed.store(true, Ordering::SeqCst);
    }

    /// Da tiempo a guardar un token que se esté renovando antes de apagar Himnos.
    pub async fn settle(&self, limit: Duration) {
        let _ = tokio::time::timeout(limit, self.inner.refresh.lock()).await;
    }

    pub fn clear_cache(&self) {
        lock(&self.inner.cache).clear();
    }

    pub fn cached(&self, request: &Request) -> Option<Loaded> {
        lock(&self.inner.cache)
            .get(request)
            .filter(|(at, _)| at.elapsed() < CACHE_TTL)
            .map(|(_, loaded)| loaded.clone())
    }

    pub fn remember(&self, request: Request, loaded: Loaded) {
        let mut cache = lock(&self.inner.cache);
        cache.retain(|_, (at, _)| at.elapsed() < CACHE_TTL);
        if cache.len() >= MAX_CACHED
            && let Some(oldest) = cache
                .iter()
                .min_by_key(|(_, (at, _))| *at)
                .map(|(key, _)| key.clone())
        {
            cache.remove(&oldest);
        }
        cache.insert(request, (Instant::now(), loaded));
    }

    async fn ensure_token(&self) -> Result<(), ApiError> {
        let _guard = self.inner.refresh.lock().await;
        let client = &self.inner.client;
        let before = auth::current_token(client)
            .await
            .map_err(|_| ApiError::Unauthorized)?;
        if !before.is_expired() {
            return Ok(());
        }
        let after = auth::ensure_fresh(client).await.map_err(|error| {
            match error.downcast_ref::<ClientError>() {
                Some(ClientError::Http(http)) => match http.as_ref() {
                    HttpError::StatusCode(response) if response.status().as_u16() == 400 => {
                        ApiError::Unauthorized
                    }
                    HttpError::StatusCode(response) => {
                        from_status(response.status().as_u16(), None)
                    }
                    HttpError::Client(_) => ApiError::Other("No hay conexión con Spotify.".into()),
                },
                _ => ApiError::Unauthorized,
            }
        })?;
        if !self.inner.closed.load(Ordering::SeqCst)
            && let Err(error) = store::save_token(&after)
        {
            tracing::warn!(error = %error, "no se pudo guardar el token renovado");
        }
        Ok(())
    }

    async fn call<T, F, Fut>(&self, request: F) -> Result<T, ApiError>
    where
        F: Fn() -> Fut,
        Fut: Future<Output = Result<T, ClientError>>,
    {
        let mut retried = false;
        loop {
            let wait = lock(&self.inner.blocked_until)
                .map(|until| until.saturating_duration_since(Instant::now()))
                .unwrap_or_default();
            if wait > MAX_WAIT {
                return Err(ApiError::RateLimited(wait));
            }
            if !wait.is_zero() {
                tokio::time::sleep(wait).await;
            }

            self.ensure_token().await?;
            match request().await.map_err(ApiError::from) {
                Err(ApiError::RateLimited(wait)) => {
                    let until = Instant::now() + wait.min(Duration::from_secs(86_400));
                    *lock(&self.inner.blocked_until) = Some(until);
                    if retried || wait > MAX_WAIT {
                        return Err(ApiError::RateLimited(wait));
                    }
                    retried = true;
                }
                other => return other,
            }
        }
    }

    async fn get_json(&self, path: &str, params: &[(&str, &str)]) -> Result<Value, ApiError> {
        let query: Query<'_> = params.iter().copied().collect();
        let client = &self.inner.client;
        let body = self.call(|| client.api_get(path, &query)).await?;
        serde_json::from_str(&body).map_err(|_| unexpected())
    }

    async fn get_page(&self, path: &str, offset: u32) -> Result<Value, ApiError> {
        let (limit, offset) = (PAGE_SIZE.to_string(), offset.to_string());
        self.get_json(path, &[("limit", &limit), ("offset", &offset)])
            .await
    }

    async fn user(&self) -> Result<(String, HimnosProfile), ApiError> {
        if let Some(user) = lock(&self.inner.user).clone() {
            return Ok(user);
        }
        let me = self.get_json("me", &[]).await?;
        let id = text(&me["id"]).ok_or_else(unexpected)?.to_owned();
        let profile = HimnosProfile {
            name: text(&me["display_name"]).unwrap_or(&id).to_owned(),
            avatar: pick_cover(&me["images"]),
        };
        *lock(&self.inner.user) = Some((id.clone(), profile.clone()));
        Ok((id, profile))
    }

    pub async fn library(&self) -> Result<HimnosLibrary, ApiError> {
        let ((_, profile), (playlists, _)) = tokio::try_join!(self.user(), self.playlists(0))?;
        Ok(HimnosLibrary {
            load: HimnosLoad::Ready,
            profile: Some(profile),
            playlists,
        })
    }

    async fn playlists(&self, offset: u32) -> Result<Chunk, ApiError> {
        let body = self.get_page("me/playlists", offset).await?;
        Ok(chunk(&body, map_playlist))
    }

    async fn albums(&self, offset: u32) -> Result<Chunk, ApiError> {
        let body = self.get_page("me/albums", offset).await?;
        Ok(chunk(&body, |entry| map_album(&entry["album"])))
    }

    async fn liked(&self, offset: u32) -> Result<Chunk, ApiError> {
        let body = self.get_page("me/tracks", offset).await?;
        Ok(chunk(&body, |entry| map_track(&entry["track"])))
    }

    async fn top(&self) -> Result<Vec<HimnosItem>, ApiError> {
        let limit = PAGE_SIZE.to_string();
        for range in ["medium_term", "long_term"] {
            let body = self
                .get_json("me/top/tracks", &[("time_range", range), ("limit", &limit)])
                .await?;
            let (items, _) = chunk(&body, map_track);
            if !items.is_empty() {
                return Ok(items);
            }
        }
        Ok(Vec::new())
    }

    async fn recent(&self) -> Result<Vec<HimnosItem>, ApiError> {
        let limit = PAGE_SIZE.to_string();
        let body = self
            .get_json("me/player/recently-played", &[("limit", &limit)])
            .await?;
        Ok(dedupe(chunk(&body, |entry| map_track(&entry["track"])).0))
    }

    async fn search(&self, query: &str, offset: u32) -> Result<Loaded, ApiError> {
        let (limit, offset_text) = (SEARCH_SIZE.to_string(), offset.to_string());
        let body = self
            .get_json(
                "search",
                &[
                    ("q", query),
                    ("type", "track,album,playlist"),
                    ("limit", &limit),
                    ("offset", &offset_text),
                ],
            )
            .await?;
        Ok(map_search(&body, offset))
    }

    async fn home(&self, filter: HimnosFilter) -> Result<Loaded, ApiError> {
        if let Some((query, label)) = filter_query(filter) {
            let mut loaded = self.search(query, 0).await?;
            for section in &mut loaded.page.sections {
                section.title = match section.id.as_str() {
                    "tracks" => label.to_owned(),
                    "albums" => format!("Álbumes · {label}"),
                    _ => format!("Playlists · {label}"),
                };
            }
            loaded.next = None;
            return Ok(loaded);
        }

        let (recent, playlists, top) = tokio::join!(self.recent(), self.playlists(0), self.top());
        let results = [
            ("recent", "Escuchado recientemente", recent),
            (
                "playlists",
                "Volver a escuchar",
                playlists.map(|chunk| chunk.0),
            ),
            ("top", "Lo que más escuchas", top),
        ];
        let mut sections = Vec::new();
        let mut failure = None;
        for (id, title, result) in results {
            match result {
                Ok(items) => sections.push(section(id, title, items)),
                Err(ApiError::Unauthorized) => return Err(ApiError::Unauthorized),
                Err(error) => failure = Some(error),
            }
        }
        if sections.is_empty()
            && let Some(error) = failure
        {
            return Err(error);
        }
        let mut loaded = loaded(sections, None);
        if let Some(error) = failure {
            loaded.page.error = error.to_string();
        }
        Ok(loaded)
    }

    pub async fn load(&self, request: &Request, offset: u32) -> Result<Loaded, ApiError> {
        let mut result = match &request.view {
            HimnosView::Home => self.home(request.filter).await?,
            HimnosView::Section { id } => {
                let home = Request::new(HimnosView::Home, "", request.filter);
                let home = match self.cached(&home) {
                    Some(cached) => cached,
                    None => self.home(request.filter).await?,
                };
                let sections = home
                    .page
                    .sections
                    .into_iter()
                    .filter(|section| &section.id == id)
                    .collect();
                loaded(sections, None)
            }
            HimnosView::Search if request.query.is_empty() => loaded(Vec::new(), None),
            HimnosView::Search => self.search(&request.query, offset).await?,
            HimnosView::Library => {
                let (playlists, albums) =
                    tokio::try_join!(self.playlists(offset), self.albums(offset))?;
                let next = playlists.1.or(albums.1);
                loaded(
                    vec![
                        section("playlists", "Tus playlists", playlists.0),
                        section("albums", "Himnarios", albums.0),
                    ],
                    next,
                )
            }
            HimnosView::Hymnals => {
                let (items, next) = self.albums(offset).await?;
                loaded(vec![section("albums", "Himnarios", items)], next)
            }
            HimnosView::Liked => {
                let (items, next) = self.liked(offset).await?;
                loaded(vec![section("tracks", "Me gusta", items)], next)
            }
            HimnosView::Collection { uri } => match parse_uri(uri) {
                Some((HimnosItemKind::Album, id)) => self.album(id, offset).await?,
                Some((HimnosItemKind::Playlist, id)) => self.playlist(id, offset).await?,
                _ => return Err(ApiError::NotFound),
            },
        };
        result.page.has_more = result.next.is_some();
        Ok(result)
    }

    async fn album(&self, id: &str, offset: u32) -> Result<Loaded, ApiError> {
        let body = self.get_json(&format!("albums/{id}"), &[]).await?;
        let header = map_album(&body).ok_or_else(unexpected)?;
        let map = |track: &Value| map_album_track(track, &header);
        let (items, next) = if offset == 0 {
            chunk(&body["tracks"], map)
        } else {
            chunk(
                &self
                    .get_page(&format!("albums/{id}/tracks"), offset)
                    .await?,
                map,
            )
        };
        let mut result = loaded(vec![section("tracks", "Canciones", items)], next);
        result.page.description = text(&body["release_date"])
            .and_then(|date| date.get(..4))
            .map_or_else(|| "Álbum".into(), |year| format!("Álbum · {year}"));
        result.page.header = Some(header);
        Ok(result)
    }

    async fn playlist(&self, id: &str, offset: u32) -> Result<Loaded, ApiError> {
        let body = self
            .get_json(
                &format!("playlists/{id}"),
                &[(
                    "fields",
                    "id,name,description,images,collaborative,owner(id,display_name)",
                )],
            )
            .await?;
        let header = map_playlist(&body).ok_or_else(unexpected)?;
        let (user_id, _) = self.user().await?;
        let own = body["owner"]["id"].as_str() == Some(user_id.as_str())
            || body["collaborative"].as_bool() == Some(true);

        let mut result = loaded(Vec::new(), None);
        result.page.description = clean_description(text(&body["description"]).unwrap_or(""));
        result.page.header = Some(header);
        if !own {
            result.page.restricted = true;
            return Ok(result);
        }

        match self
            .get_page(&format!("playlists/{id}/items"), offset)
            .await
        {
            Ok(page) => {
                let (items, next) = chunk(&page, map_playlist_entry);
                result.page.sections = vec![section("tracks", "Canciones", items)];
                result.next = next;
            }
            Err(ApiError::Forbidden | ApiError::NotFound) => result.page.restricted = true,
            Err(error) => return Err(error),
        }
        Ok(result)
    }

    pub async fn contains(&self, uris: &[String]) -> Result<BTreeMap<String, bool>, ApiError> {
        let client = &self.inner.client;
        let mut liked = BTreeMap::new();
        for batch in uris.chunks(LIKE_BATCH) {
            let ids: Vec<(&String, LibraryId<'_>)> = batch
                .iter()
                .filter_map(|uri| Some((uri, LibraryId::Track(TrackId::from_uri(uri).ok()?))))
                .collect();
            if ids.is_empty() {
                continue;
            }
            let flags = self
                .call(|| client.library_contains(ids.iter().map(|(_, id)| id.as_ref())))
                .await?;
            liked.extend(ids.iter().map(|(uri, _)| (*uri).clone()).zip(flags));
        }
        Ok(liked)
    }

    pub async fn set_liked(&self, uri: &str, liked: bool) -> Result<(), ApiError> {
        let client = &self.inner.client;
        let id = TrackId::from_uri(uri).map_err(|_| ApiError::NotFound)?;
        if liked {
            self.call(|| client.library_add([LibraryId::Track(id.as_ref())]))
                .await?;
        } else {
            self.call(|| client.library_remove([LibraryId::Track(id.as_ref())]))
                .await?;
        }
        lock(&self.inner.cache).retain(|request, _| request.view != HimnosView::Liked);
        Ok(())
    }

    async fn device(&self, name: &str) -> Result<String, ApiError> {
        if let Some(id) = lock(&self.inner.device).clone() {
            return Ok(id);
        }
        let body = self.get_json("me/player/devices", &[]).await?;
        let id = body["devices"]
            .as_array()
            .and_then(|devices| devices.iter().find(|device| device["name"] == name))
            .and_then(|device| device["id"].as_str())
            .ok_or(ApiError::NotFound)?
            .to_owned();
        *lock(&self.inner.device) = Some(id.clone());
        Ok(id)
    }

    /// Empieza a reproducir en el dispositivo indicado.
    pub async fn start_playback(&self, device: &str, body: &Value) -> Result<(), ApiError> {
        let id = self.device(device).await?;
        let query = url::form_urlencoded::Serializer::new(String::new())
            .append_pair("device_id", &id)
            .finish();
        let path = format!("me/player/play?{query}");
        let client = &self.inner.client;
        let result = self.call(|| client.api_put(&path, body)).await;
        if result.is_err() {
            *lock(&self.inner.device) = None;
        }
        result.map(drop)
    }
}

pub fn context_body(context: &str, track: &str) -> Value {
    json!({ "context_uri": context, "offset": { "uri": track } })
}

pub fn list_body(uris: &[String], offset: usize) -> Value {
    json!({ "uris": uris, "offset": { "position": offset } })
}

type Chunk = (Vec<HimnosItem>, Option<u32>);

fn chunk(body: &Value, map: impl FnMut(&Value) -> Option<HimnosItem>) -> Chunk {
    let items = body["items"]
        .as_array()
        .map(|items| items.iter().filter_map(map).collect())
        .unwrap_or_default();
    let number = |field: &str| {
        body[field]
            .as_u64()
            .and_then(|value| u32::try_from(value).ok())
            .unwrap_or(0)
    };
    let next = body["next"]
        .is_string()
        .then(|| number("offset") + number("limit").max(1));
    (items, next)
}

fn section(id: &str, title: &str, items: Vec<HimnosItem>) -> HimnosSection {
    HimnosSection {
        id: id.into(),
        title: title.into(),
        items,
    }
}

fn loaded(sections: Vec<HimnosSection>, next: Option<u32>) -> Loaded {
    Loaded {
        page: HimnosPage {
            load: HimnosLoad::Ready,
            sections,
            ..HimnosPage::default()
        },
        next,
    }
}

/// Añade a una página los resultados de la siguiente.
pub fn append(target: &mut Loaded, more: Loaded) {
    for extra in more.page.sections {
        match target
            .page
            .sections
            .iter_mut()
            .find(|section| section.id == extra.id)
        {
            Some(section) => section.items.extend(extra.items),
            None => target.page.sections.push(extra),
        }
    }
    target.next = more.next;
    target.page.has_more = more.next.is_some();
    target.page.loading_more = false;
}

fn filter_query(filter: HimnosFilter) -> Option<(&'static str, &'static str)> {
    match filter {
        HimnosFilter::All => None,
        HimnosFilter::Hymns => Some(("himnos cristianos", "Himnos")),
        HimnosFilter::Choruses => Some(("coros cristianos", "Coros")),
        HimnosFilter::Praise => Some(("alabanzas cristianas", "Alabanzas")),
        HimnosFilter::Instrumental => Some(("música cristiana instrumental", "Instrumental")),
    }
}

fn dedupe(mut items: Vec<HimnosItem>) -> Vec<HimnosItem> {
    let mut seen = HashSet::new();
    items.retain(|item| seen.insert(item.uri.clone()));
    items
}

// Spotify retira campos de sus respuestas y los modelos de rspotify fallan sin
// ellos, así que aquí solo se leen los campos que Himnos usa.

fn text(value: &Value) -> Option<&str> {
    value.as_str().filter(|text| !text.is_empty())
}

fn uri_of(kind: &str, value: &Value) -> Option<String> {
    let uri = format!("spotify:{kind}:{}", text(&value["id"])?);
    parse_uri(&uri)?;
    Some(uri)
}

/// Elige la imagen más pequeña que aún se vea nítida en una tarjeta.
fn pick_cover(images: &Value) -> Option<String> {
    let images = images.as_array()?;
    images
        .iter()
        .filter_map(|image| Some((image["width"].as_u64()?, image)))
        .filter(|(width, _)| *width >= 160)
        .min_by_key(|(width, _)| *width)
        .map(|(_, image)| image)
        .or_else(|| images.first())
        .and_then(|image| covers::key_for(text(&image["url"])?))
}

fn artists(value: &Value) -> String {
    value["artists"]
        .as_array()
        .map(|list| {
            list.iter()
                .filter_map(|artist| text(&artist["name"]))
                .collect::<Vec<_>>()
                .join(", ")
        })
        .unwrap_or_default()
}

fn map_track(track: &Value) -> Option<HimnosItem> {
    if track["is_local"] == true
        || track["is_playable"] == false
        || text(&track["type"]).is_some_and(|kind| kind != "track")
    {
        return None;
    }
    Some(HimnosItem {
        uri: uri_of("track", track)?,
        kind: HimnosItemKind::Track,
        title: text(&track["name"]).unwrap_or("Sin título").to_owned(),
        subtitle: artists(track),
        album: text(&track["album"]["name"]).unwrap_or_default().to_owned(),
        cover: pick_cover(&track["album"]["images"]),
        duration_ms: track["duration_ms"].as_u64().unwrap_or(0),
    })
}

fn map_album_track(track: &Value, album: &HimnosItem) -> Option<HimnosItem> {
    Some(HimnosItem {
        album: album.title.clone(),
        cover: album.cover.clone(),
        ..map_track(track)?
    })
}

fn map_playlist_entry(entry: &Value) -> Option<HimnosItem> {
    if entry["is_local"] == true {
        return None;
    }
    // En 2026 Spotify renombró `track` a `item`.
    map_track(entry.get("item").unwrap_or(&entry["track"]))
}

fn map_album(album: &Value) -> Option<HimnosItem> {
    Some(HimnosItem {
        uri: uri_of("album", album)?,
        kind: HimnosItemKind::Album,
        title: text(&album["name"]).unwrap_or("Álbum").to_owned(),
        subtitle: artists(album),
        cover: pick_cover(&album["images"]),
        ..HimnosItem::default()
    })
}

fn map_playlist(value: &Value) -> Option<HimnosItem> {
    Some(HimnosItem {
        uri: uri_of("playlist", value)?,
        kind: HimnosItemKind::Playlist,
        title: text(&value["name"]).unwrap_or("Playlist").to_owned(),
        subtitle: text(&value["owner"]["display_name"])
            .unwrap_or("Playlist")
            .to_owned(),
        cover: pick_cover(&value["images"]),
        ..HimnosItem::default()
    })
}

fn map_search(body: &Value, offset: u32) -> Loaded {
    let tracks = chunk(&body["tracks"], map_track);
    let albums = chunk(&body["albums"], map_album);
    let playlists = chunk(&body["playlists"], map_playlist);
    let more = tracks.1.is_some() || albums.1.is_some() || playlists.1.is_some();
    // Spotify no pagina búsquedas más allá del resultado 1000.
    let next = (more && offset + SEARCH_SIZE < 200).then_some(offset + SEARCH_SIZE);
    loaded(
        vec![
            section("tracks", "Canciones", tracks.0),
            section("albums", "Álbumes", albums.0),
            section("playlists", "Playlists", playlists.0),
        ],
        next,
    )
}

/// Las descripciones de Spotify traen entidades y enlaces HTML.
fn clean_description(raw: &str) -> String {
    let mut text = String::with_capacity(raw.len());
    let mut in_tag = false;
    for character in raw.chars() {
        match character {
            '<' => in_tag = true,
            '>' if in_tag => in_tag = false,
            _ if !in_tag => text.push(character),
            _ => {}
        }
    }
    text.replace("&#x27;", "'")
        .replace("&#39;", "'")
        .replace("&#x2F;", "/")
        .replace("&quot;", "\"")
        .replace("&amp;", "&")
        .trim()
        .to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track_json(id: &str) -> Value {
        json!({
            "album": {
                "artists": [], "external_urls": {}, "id": "alb1", "name": "Himnario",
                "images": [
                    { "url": "https://i.scdn.co/image/640", "width": 640, "height": 640 },
                    { "url": "https://i.scdn.co/image/300", "width": 300, "height": 300 },
                    { "url": "https://i.scdn.co/image/64", "width": 64, "height": 64 }
                ]
            },
            "artists": [
                { "external_urls": {}, "name": "Ana" },
                { "external_urls": {}, "name": "Luis" }
            ],
            "disc_number": 1, "duration_ms": 185000, "explicit": false,
            "external_ids": {}, "external_urls": {}, "id": id, "is_local": false,
            "name": "Sublime gracia", "track_number": 1, "type": "track"
        })
    }

    #[test]
    fn maps_search_results() {
        let body = json!({
            "tracks": { "items": [track_json("t1"), { "broken": true }], "next": "x", "offset": 0, "limit": 10 },
            "albums": { "items": [track_json("t1")["album"].clone()], "next": null },
            "playlists": { "items": [null, { "id": "p1", "name": "Coros", "images": null, "owner": { "display_name": "Eva" } }], "next": null }
        });
        let result = map_search(&body, 0);
        assert_eq!(result.next, Some(10));
        let sections = &result.page.sections;
        assert_eq!(sections[0].items.len(), 1);
        let track = &sections[0].items[0];
        assert_eq!(track.uri, "spotify:track:t1");
        assert_eq!(track.subtitle, "Ana, Luis");
        assert_eq!(track.album, "Himnario");
        assert_eq!(track.duration_ms, 185_000);
        assert_eq!(track.cover, covers::key_for("https://i.scdn.co/image/300"));
        assert_eq!(sections[1].items[0].kind, HimnosItemKind::Album);
        assert_eq!(sections[2].items[0].subtitle, "Eva");
        assert_eq!(sections[2].items[0].cover, None);
    }

    #[test]
    fn removes_repeated_and_merges_pages() {
        let track = map_track(&track_json("t1")).unwrap();
        assert_eq!(dedupe(vec![track.clone(), track.clone()]).len(), 1);

        let mut page = loaded(vec![section("tracks", "A", vec![track.clone()])], Some(50));
        append(
            &mut page,
            loaded(vec![section("tracks", "A", vec![track])], None),
        );
        assert_eq!(page.page.sections[0].items.len(), 2);
        assert!(!page.page.has_more);
    }

    /// Recorre el catálogo con la sesión guardada en este equipo.
    #[tokio::test]
    #[ignore = "requiere una sesión de Spotify"]
    async fn loads_live_catalog() {
        let config = crate::config::load().unwrap();
        let token = store::load_token().unwrap().unwrap();
        let full = auth::has_required_scopes(&token);
        let catalog = Catalog::new(auth::restore_client(&config.client_id, token));
        let load = |view, query, filter| {
            let request = Request::new(view, query, filter);
            let catalog = catalog.clone();
            async move { catalog.load(&request, 0).await.unwrap().page }
        };

        let found = load(HimnosView::Search, "himnos", HimnosFilter::All).await;
        for section in &found.sections {
            println!("{}: {}", section.id, section.items.len());
            assert!(!section.items.is_empty());
        }
        let filtered = load(HimnosView::Home, "", HimnosFilter::Instrumental).await;
        assert!(!filtered.sections[0].items.is_empty());

        let album = found.sections[1].items[0].uri.clone();
        let page = load(HimnosView::Collection { uri: album }, "", HimnosFilter::All).await;
        assert!(!page.sections[0].items.is_empty());

        let playlist = found.sections[2].items[0].uri.clone();
        let page = load(
            HimnosView::Collection { uri: playlist },
            "",
            HimnosFilter::All,
        )
        .await;
        println!("playlist ajena restringida: {}", page.restricted);

        if full {
            let library = catalog.library().await.unwrap();
            for view in [
                HimnosView::Home,
                HimnosView::Library,
                HimnosView::Hymnals,
                HimnosView::Liked,
            ] {
                load(view, "", HimnosFilter::All).await;
            }
            for item in library.playlists.iter().take(3) {
                let uri = item.uri.clone();
                load(HimnosView::Collection { uri }, "", HimnosFilter::All).await;
            }
            let uri = found.sections[0].items[0].uri.clone();
            assert_eq!(catalog.contains(&[uri]).await.unwrap().len(), 1);
        }
    }

    #[test]
    fn maps_playlist_entries_old_and_new() {
        let track = track_json("t1");
        assert!(map_playlist_entry(&json!({ "item": track })).is_some());
        assert!(map_playlist_entry(&json!({ "track": track })).is_some());
        assert!(map_playlist_entry(&json!({ "item": null })).is_none());
        assert!(
            map_playlist_entry(&json!({ "item": { "id": "e1", "type": "episode" } })).is_none()
        );
    }

    #[test]
    fn reads_retry_after() {
        assert_eq!(
            from_status(429, Some("7")),
            ApiError::RateLimited(Duration::from_secs(7))
        );
        assert_eq!(from_status(429, None), ApiError::RateLimited(DEFAULT_RETRY));
        assert_eq!(from_status(403, None), ApiError::Forbidden);
    }

    #[test]
    fn validates_uris() {
        assert_eq!(
            web_url("spotify:playlist:abc123").as_deref(),
            Some("https://open.spotify.com/playlist/abc123")
        );
        assert!(web_url("spotify:track:../x").is_none());
        assert!(web_url("spotify:user:abc").is_none());
        assert!(web_url("file:///C:/Windows").is_none());
        assert_eq!(
            clean_description("Coros &amp; <a href=\"x\">más</a>"),
            "Coros & más"
        );
    }
}
