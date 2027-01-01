use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use anyhow::Context;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use tokio::sync::Semaphore;
use url::Url;

const MAX_CACHE_BYTES: usize = 8 * 1024 * 1024;
const MAX_COVER_BYTES: usize = 4 * 1024 * 1024;
const MAX_DOWNLOADS: usize = 6;
const ALLOWED_DOMAINS: [&str; 2] = ["scdn.co", "spotifycdn.com"];

#[derive(Debug, Clone)]
pub struct Cover {
    pub mime: &'static str,
    pub bytes: Arc<[u8]>,
}

/// Convierte una URL de imagen de Spotify en la clave que recibe la interfaz.
pub fn key_for(url: &str) -> Option<String> {
    let url = allowed_url(url)?;
    Some(URL_SAFE_NO_PAD.encode(url.as_str()))
}

fn url_for(key: &str) -> anyhow::Result<Url> {
    let raw = URL_SAFE_NO_PAD
        .decode(key)
        .ok()
        .and_then(|bytes| String::from_utf8(bytes).ok())
        .context("clave de carátula no válida")?;
    allowed_url(&raw).context("dominio de carátula no permitido")
}

fn allowed_url(raw: &str) -> Option<Url> {
    let url = Url::parse(raw).ok()?;
    let host = url.host_str()?;
    let allowed = ALLOWED_DOMAINS.iter().any(|domain| {
        host == *domain
            || host
                .strip_suffix(domain)
                .is_some_and(|prefix| prefix.ends_with('.'))
    });
    let clean = url.scheme() == "https"
        && url.port().is_none()
        && url.username().is_empty()
        && url.password().is_none();
    (allowed && clean).then_some(url)
}

/// Descarga carátulas bajo demanda y conserva las más recientes en memoria.
#[derive(Clone)]
pub struct CoverStore {
    inner: Arc<Inner>,
}

struct Inner {
    http: reqwest::Client,
    cache: Mutex<Cache>,
    permits: Semaphore,
}

impl CoverStore {
    pub fn new() -> anyhow::Result<Self> {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(15))
            .redirect(reqwest::redirect::Policy::custom(|attempt| {
                if attempt.previous().len() < 3 && allowed_url(attempt.url().as_str()).is_some() {
                    attempt.follow()
                } else {
                    attempt.stop()
                }
            }))
            .build()
            .context("no se pudo crear el cliente de carátulas")?;
        Ok(Self {
            inner: Arc::new(Inner {
                http,
                cache: Mutex::default(),
                permits: Semaphore::new(MAX_DOWNLOADS),
            }),
        })
    }

    pub async fn get(&self, key: &str) -> anyhow::Result<Cover> {
        let url = url_for(key)?;
        if let Some(cover) = self.cached(key) {
            return Ok(cover);
        }
        let _permit = self.inner.permits.acquire().await?;
        if let Some(cover) = self.cached(key) {
            return Ok(cover);
        }

        let mut response = self
            .inner
            .http
            .get(url)
            .send()
            .await
            .and_then(reqwest::Response::error_for_status)
            .context("no se pudo descargar la carátula")?;
        let mut bytes = Vec::new();
        while let Some(chunk) = response
            .chunk()
            .await
            .context("no se pudo leer la carátula")?
        {
            anyhow::ensure!(
                bytes.len() + chunk.len() <= MAX_COVER_BYTES,
                "la carátula es demasiado grande"
            );
            bytes.extend_from_slice(&chunk);
        }
        let cover = Cover {
            mime: mime_of(&bytes)?,
            bytes: bytes.into(),
        };
        self.inner
            .cache
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(key, cover.clone());
        Ok(cover)
    }

    /// Vacía la caché cuando la interfaz deja de mostrar carátulas.
    pub fn clear(&self) {
        *self
            .inner
            .cache
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Cache::default();
    }

    fn cached(&self, key: &str) -> Option<Cover> {
        self.inner
            .cache
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .covers
            .get(key)
            .cloned()
    }
}

#[derive(Default)]
struct Cache {
    order: VecDeque<String>,
    covers: HashMap<String, Cover>,
    size: usize,
}

impl Cache {
    fn insert(&mut self, key: &str, cover: Cover) {
        if self.covers.contains_key(key) {
            return;
        }
        self.size += cover.bytes.len();
        self.order.push_back(key.to_owned());
        self.covers.insert(key.to_owned(), cover);
        while self.size > MAX_CACHE_BYTES
            && let Some(oldest) = self.order.pop_front()
        {
            if let Some(removed) = self.covers.remove(&oldest) {
                self.size -= removed.bytes.len();
            }
        }
    }
}

fn mime_of(bytes: &[u8]) -> anyhow::Result<&'static str> {
    match bytes {
        [0xFF, 0xD8, 0xFF, ..] => Ok("image/jpeg"),
        [0x89, b'P', b'N', b'G', ..] => Ok("image/png"),
        [
            b'R',
            b'I',
            b'F',
            b'F',
            _,
            _,
            _,
            _,
            b'W',
            b'E',
            b'B',
            b'P',
            ..,
        ] => Ok("image/webp"),
        _ => anyhow::bail!("la carátula tiene un formato desconocido"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_only_spotify_image_hosts() {
        for url in [
            "https://i.scdn.co/image/ab67616d",
            "https://mosaic.scdn.co/300/abc",
            "https://image-cdn-ak.spotifycdn.com/image/abc",
        ] {
            let key = key_for(url).unwrap();
            assert_eq!(url_for(&key).unwrap().as_str(), url);
        }
        for url in [
            "http://i.scdn.co/image/abc",
            "https://evilscdn.co/image/abc",
            "https://i.scdn.co.example.org/a",
            "https://i.scdn.co:8443/a",
            "https://user@i.scdn.co/a",
            "https://127.0.0.1/a",
            "file:///C:/Windows/win.ini",
        ] {
            assert!(key_for(url).is_none(), "{url}");
            assert!(url_for(&URL_SAFE_NO_PAD.encode(url)).is_err(), "{url}");
        }
        assert!(url_for("***").is_err());
    }

    #[test]
    fn recognizes_known_formats() {
        assert_eq!(mime_of(&[0xFF, 0xD8, 0xFF]).unwrap(), "image/jpeg");
        assert_eq!(mime_of(b"\x89PNG\r\n").unwrap(), "image/png");
        assert_eq!(mime_of(b"RIFF\0\0\0\0WEBP").unwrap(), "image/webp");
        assert!(mime_of(b"<svg/>").is_err());
    }

    #[test]
    fn clears_cached_covers() {
        let store = CoverStore::new().unwrap();
        store.inner.cache.lock().unwrap().insert(
            "a",
            Cover {
                mime: "image/png",
                bytes: vec![1, 2, 3].into(),
            },
        );
        assert!(store.cached("a").is_some());
        store.clear();
        assert!(store.cached("a").is_none());
    }

    #[test]
    fn evicts_oldest_covers_over_the_limit() {
        let mut cache = Cache::default();
        let bytes: Arc<[u8]> = vec![0; MAX_COVER_BYTES].into();
        let count = MAX_CACHE_BYTES / MAX_COVER_BYTES;
        for index in 0..=count {
            cache.insert(
                &index.to_string(),
                Cover {
                    mime: "image/jpeg",
                    bytes: bytes.clone(),
                },
            );
        }
        assert_eq!(cache.size, MAX_CACHE_BYTES);
        assert!(!cache.covers.contains_key("0"));
        assert!(cache.covers.contains_key(&count.to_string()));
    }
}
