use anyhow::Context;
use keyring::Entry;
use rspotify::Token;

const SERVICE: &str = "himnos";
const LEGACY_SERVICE: &str = "surco";
const USER: &str = "spotify-oauth";
/// Credencial que usaba la versión con librespot.
const OBSOLETE_USER: &str = "spotify-audio";

fn entry(service: &str, user: &str) -> anyhow::Result<Entry> {
    Entry::new(service, user).context("no se pudo abrir el Administrador de credenciales")
}

pub fn save_token(token: &Token) -> anyhow::Result<()> {
    let payload =
        serde_json::to_string(token).context("no se pudo serializar la credencial de Spotify")?;
    entry(SERVICE, USER)?
        .set_password(&payload)
        .context("no se pudo guardar la credencial en el Administrador de credenciales")
}

pub fn load_token() -> anyhow::Result<Option<Token>> {
    if let Some(token) = read(SERVICE)? {
        return Ok(Some(token));
    }

    if let Some(token) = read(LEGACY_SERVICE)? {
        save_token(&token)?;
        tracing::info!("token de Spotify migrado al servicio himnos");
        return Ok(Some(token));
    }

    Ok(None)
}

pub fn delete_token() -> anyhow::Result<()> {
    delete(LEGACY_SERVICE, USER)?;
    delete(SERVICE, USER)
}

pub fn delete_obsolete() {
    if let Err(error) = delete(SERVICE, OBSOLETE_USER) {
        tracing::warn!(error = %error, "no se pudo borrar la credencial antigua de audio");
    }
}

fn delete(service: &str, user: &str) -> anyhow::Result<()> {
    match entry(service, user)?.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(error) => Err(error).context("no se pudo borrar la credencial de Spotify"),
    }
}

fn read(service: &str) -> anyhow::Result<Option<Token>> {
    match entry(service, USER)?.get_password() {
        Ok(payload) => serde_json::from_str(&payload)
            .map(Some)
            .map_err(|_| anyhow::anyhow!("la credencial guardada no es válida")),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(error) => {
            Err(error).context("no se pudo leer la credencial del Administrador de credenciales")
        }
    }
}
