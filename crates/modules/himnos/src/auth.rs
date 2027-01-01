use std::collections::HashSet;
use std::time::Duration;

use anyhow::Context;
use rspotify::{AuthCodePkceSpotify, Config, Credentials, OAuth, Token, prelude::*, scopes};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use url::Url;

use crate::config;

const LOGIN_TIMEOUT: Duration = Duration::from_secs(180);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(5);

pub fn build_client(client_id: &str) -> AuthCodePkceSpotify {
    AuthCodePkceSpotify::with_config(credentials(client_id), oauth(), client_config())
}

pub fn restore_client(client_id: &str, token: Token) -> AuthCodePkceSpotify {
    AuthCodePkceSpotify::from_token_with_config(
        token,
        credentials(client_id),
        oauth(),
        client_config(),
    )
}

/// Indica si el token guardado cubre todos los permisos que Himnos necesita.
pub fn has_required_scopes(token: &Token) -> bool {
    required_scopes().is_subset(&token.scopes)
}

pub async fn login(client: &mut AuthCodePkceSpotify) -> anyhow::Result<Token> {
    let authorize_url = client
        .get_authorize_url(None)
        .context("no se pudo crear la URL de autorización PKCE")?;
    let expected_state = client.oauth.state.clone();
    let redirect = Url::parse(&client.oauth.redirect_uri)
        .context("la URL de retorno de OAuth no es válida")?;
    let port = redirect
        .port()
        .context("la URL de retorno de OAuth no tiene puerto")?;

    let listener = TcpListener::bind(("127.0.0.1", port))
        .await
        .with_context(|| format!("no se pudo abrir el puerto {port} para el callback OAuth"))?;
    webbrowser::open(&authorize_url)
        .context("no se pudo abrir el navegador para iniciar sesión")?;
    tracing::info!("esperando el callback OAuth en {redirect}");

    let parsed = tokio::time::timeout(LOGIN_TIMEOUT, wait_for_callback(listener, &redirect))
        .await
        .context("se agotó el tiempo para iniciar sesión; inténtalo de nuevo")??;
    let mut code = None;
    let mut state = None;
    let mut error = None;
    for (key, value) in parsed.query_pairs() {
        match key.as_ref() {
            "code" => code = Some(value.into_owned()),
            "state" => state = Some(value.into_owned()),
            "error" => error = Some(value.into_owned()),
            _ => {}
        }
    }

    if let Some(error) = error {
        anyhow::bail!("Spotify rechazó el inicio de sesión: {error}");
    }
    if state.as_deref() != Some(expected_state.as_str()) {
        anyhow::bail!("el state del callback OAuth no coincide");
    }
    let code = code.context("el callback OAuth no trajo un código")?;

    client
        .request_token(&code)
        .await
        .context("no se pudo intercambiar el código PKCE")?;

    current_token(client).await
}

pub async fn ensure_fresh(client: &AuthCodePkceSpotify) -> anyhow::Result<Token> {
    let token = current_token(client).await?;
    if !token.is_expired() {
        return Ok(token);
    }
    // rspotify, si no hay refresh token, deja el cliente sin sesión.
    anyhow::ensure!(
        has_refresh_token(&token),
        "Tu sesión de Spotify caducó. Inicia sesión de nuevo."
    );
    client
        .refresh_token()
        .await
        .context("no se pudo refrescar el token de Spotify")?;
    let fresh = retain_session(current_token(client).await?, &token);
    *client
        .token
        .lock()
        .await
        .map_err(|_| anyhow::anyhow!("no se pudo guardar el token de Spotify"))? =
        Some(fresh.clone());
    Ok(fresh)
}

fn has_refresh_token(token: &Token) -> bool {
    token
        .refresh_token
        .as_ref()
        .is_some_and(|value| !value.is_empty())
}

/// Spotify puede omitir permisos o el refresh token si no cambiaron.
fn retain_session(mut fresh: Token, previous: &Token) -> Token {
    if fresh.scopes.is_empty() {
        fresh.scopes = previous.scopes.clone();
    }
    if !has_refresh_token(&fresh) {
        fresh.refresh_token = previous.refresh_token.clone();
    }
    fresh
}

pub async fn current_token(client: &AuthCodePkceSpotify) -> anyhow::Result<Token> {
    client
        .token
        .lock()
        .await
        .map_err(|_| anyhow::anyhow!("no se pudo leer el token de Spotify"))?
        .clone()
        .context("no hay un token de Spotify activo")
}

async fn wait_for_callback(listener: TcpListener, redirect: &Url) -> anyhow::Result<Url> {
    let mut buffer = vec![0_u8; 4096];
    loop {
        let (mut stream, _) = listener
            .accept()
            .await
            .context("no se recibió el callback OAuth")?;

        // Los navegadores abren conexiones vacías o piden /favicon.ico; se ignoran.
        let Ok(Ok(read)) = tokio::time::timeout(REQUEST_TIMEOUT, stream.read(&mut buffer)).await
        else {
            continue;
        };
        let request = String::from_utf8_lossy(&buffer[..read]);
        let Some(callback) = parse_callback(&request, redirect) else {
            continue;
        };

        let body = "<html><body><p>Ya puedes volver a Himnos.</p></body></html>";
        let response = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        stream
            .write_all(response.as_bytes())
            .await
            .context("no se pudo responder al navegador")?;

        return Ok(callback);
    }
}

fn parse_callback(request: &str, redirect: &Url) -> Option<Url> {
    let target = request.lines().next()?.split_whitespace().nth(1)?;
    let (path, query) = target.split_once('?')?;
    if path != redirect.path() {
        return None;
    }
    let mut callback = redirect.clone();
    callback.set_query(Some(query));
    Some(callback)
}

fn credentials(client_id: &str) -> Credentials {
    Credentials::new_pkce(client_id)
}

fn required_scopes() -> HashSet<String> {
    scopes!(
        "user-read-private",
        "user-read-recently-played",
        "user-top-read",
        "user-library-read",
        "user-library-modify",
        "playlist-read-private",
        "playlist-read-collaborative",
        // Soloist no puede empezar una lista desde una canción concreta.
        "user-read-playback-state",
        "user-modify-playback-state"
    )
}

fn oauth() -> OAuth {
    OAuth {
        redirect_uri: config::redirect_uri().to_owned(),
        state: random_state(),
        scopes: required_scopes(),
        proxies: None,
    }
}

fn client_config() -> Config {
    Config {
        token_cached: false,
        // El catálogo serializa el refresco para no rotar el token dos veces.
        token_refreshing: false,
        ..Config::default()
    }
}

fn random_state() -> String {
    use rand::Rng;
    const CHARSET: &[u8] = b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";
    let mut rng = rand::rng();
    (0..32)
        .map(|_| CHARSET[rng.random_range(0..CHARSET.len())] as char)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_missing_scopes() {
        let mut token = Token {
            scopes: scopes!("streaming"),
            ..Token::default()
        };
        assert!(!has_required_scopes(&token));

        token.scopes = required_scopes();
        token.scopes.insert("streaming".into());
        assert!(has_required_scopes(&token));

        token.scopes.remove("user-library-modify");
        assert!(!has_required_scopes(&token));
    }

    #[test]
    fn keeps_refresh_token_when_spotify_omits_it() {
        let previous = Token {
            refresh_token: Some("refresh-previo".into()),
            scopes: required_scopes(),
            ..Token::default()
        };
        let fresh = Token {
            access_token: "nuevo".into(),
            refresh_token: None,
            scopes: HashSet::new(),
            ..Token::default()
        };
        let kept = retain_session(fresh, &previous);
        assert_eq!(kept.refresh_token.as_deref(), Some("refresh-previo"));
        assert!(has_required_scopes(&kept));
        assert!(!has_refresh_token(&Token::default()));
    }

    #[test]
    fn parses_only_the_callback_path() {
        let redirect = Url::parse(config::redirect_uri()).unwrap();
        let callback = parse_callback("GET /callback?code=abc HTTP/1.1\r\n", &redirect).unwrap();
        assert_eq!(callback.query(), Some("code=abc"));
        assert!(parse_callback("GET /favicon.ico HTTP/1.1\r\n", &redirect).is_none());
    }
}
