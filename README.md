# Notch

Aplicación de escritorio modular. El notch coordina y presenta; la lógica vive en Rust.

## Requisitos

- Bun
- Rust (toolchain MSVC)
- Microsoft C++ Build Tools
- WebView2

## Desarrollo

```bash
bun install
bun run tauri dev
```

## Himnos

Cliente de Spotify integrado. Se abre desde el panel expandido del notch.

- Requiere una cuenta Spotify Premium y una app en [Spotify Developer Dashboard](https://developer.spotify.com/dashboard).
- Redirect URI: `http://127.0.0.1:43821/callback`.
- El Client ID se lee de `%APPDATA%\notch\himnos\config.toml` o de `HIMNOS_CLIENT_ID`. Si falta, el notch lo pide.
- El inicio de sesión usa OAuth PKCE en el navegador. El token se guarda en el Administrador de credenciales (`service=himnos`, `user=spotify-oauth`).
- Si la sesión guardada no tiene todos los permisos necesarios, Himnos pide iniciar sesión de nuevo.
- Tras iniciar sesión, el notch se amplía a 1100 x 680 px, ajustado al área útil del monitor.
- Las carátulas se sirven con el protocolo `himnos-cover`, que solo descarga de `scdn.co` y `spotifycdn.com`.
- Spotify solo entrega las canciones de playlists propias o colaborativas. Las demás se pueden reproducir completas o abrir en Spotify.

### Audio con Spotify Soloist

El audio lo reproduce [Spotify Soloist](https://developer.spotify.com/documentation/soloist/), el reproductor oficial sin interfaz, que corre como proceso aparte mientras Himnos está abierto.

1. Genera una clave en [Spotify Soloist API Key](https://developer.spotify.com/dashboard/soloist) y pégala en Himnos. La app descarga Soloist desde Spotify.
2. Abre la app de escritorio de Spotify, pon una canción y elige el dispositivo «Himnos» en Spotify Connect. Solo hace falta una vez. El botón «Abrir Spotify» abre la app o, si no está instalada, su página de descarga. El reproductor web no detecta dispositivos sin vincular.
3. Si lo vinculas desde un móvil y «Himnos» no aparece, permite `soloist.exe` en el firewall, desactiva la VPN o conecta el equipo al punto de acceso del móvil para esa primera vinculación.

- El ejecutable, la clave, la sesión y la caché de Soloist viven en `%APPDATA%\notch\himnos\soloist`. No se incluye en el repositorio ni en el instalador.
- Himnos controla Soloist por WebSocket en `127.0.0.1`. Para empezar una lista desde una canción concreta usa `PUT /me/player/play`; si esa llamada falla, avanza con su propia cola.
- Las versiones de Soloist caducan a los 90 días. Himnos descarga una nueva cuando ocurre.
- El volumen se guarda en `config.toml`.

Atajos: `Espacio` reproduce o pausa, `Ctrl+K` busca, `Alt+←` y `Alt+→` navegan, `Esc` contrae el notch.

Pruebas que requieren red o una sesión guardada:

```bash
cargo test -p notch-himnos -- --ignored --nocapture
```

## Calidad

```bash
bun run format
bun run lint
bun run test
bun run check
```
