use std::collections::BTreeMap;
use std::fmt;

use serde::{Deserialize, Serialize};

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "action",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum HimnosCommand {
    Sync,
    SetClientId {
        client_id: String,
    },
    Login,
    Logout,
    DismissMessage,
    ToggleEnlarged,

    /// Guarda la clave de Spotify Soloist y arranca el reproductor.
    SetAudioKey {
        key: String,
    },
    RetryAudio,
    OpenAudioKeyPage,
    OpenSpotifyApp,

    Navigate {
        view: HimnosView,
    },
    Back,
    Forward,
    Search {
        query: String,
    },
    SetFilter {
        filter: HimnosFilter,
    },
    Reload,
    LoadMore,
    SetLiked {
        uri: String,
        liked: bool,
    },
    OpenInSpotify {
        uri: String,
    },

    /// Reproduce la lista de una sección de la página actual desde `index`.
    PlaySection {
        section: String,
        index: usize,
    },
    /// Reproduce un álbum, una playlist o una canción suelta.
    PlayUri {
        uri: String,
    },
    TogglePlay,
    Next,
    Previous,
    Seek {
        position_ms: u64,
    },
    SetVolume {
        volume: u8,
    },
    ToggleMute,
    ToggleShuffle,
    CycleRepeat,
    Enqueue {
        uri: String,
    },
    PlayQueued {
        index: usize,
    },
    ToggleQueue,
}

impl fmt::Debug for HimnosCommand {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Solo el nombre, para que la clave de audio no termine en un log.
        f.write_str(match self {
            Self::Sync => "Sync",
            Self::SetClientId { .. } => "SetClientId",
            Self::Login => "Login",
            Self::Logout => "Logout",
            Self::DismissMessage => "DismissMessage",
            Self::ToggleEnlarged => "ToggleEnlarged",
            Self::SetAudioKey { .. } => "SetAudioKey",
            Self::RetryAudio => "RetryAudio",
            Self::OpenAudioKeyPage => "OpenAudioKeyPage",
            Self::OpenSpotifyApp => "OpenSpotifyApp",
            Self::Navigate { .. } => "Navigate",
            Self::Back => "Back",
            Self::Forward => "Forward",
            Self::Search { .. } => "Search",
            Self::SetFilter { .. } => "SetFilter",
            Self::Reload => "Reload",
            Self::LoadMore => "LoadMore",
            Self::SetLiked { .. } => "SetLiked",
            Self::OpenInSpotify { .. } => "OpenInSpotify",
            Self::PlaySection { .. } => "PlaySection",
            Self::PlayUri { .. } => "PlayUri",
            Self::TogglePlay => "TogglePlay",
            Self::Next => "Next",
            Self::Previous => "Previous",
            Self::Seek { .. } => "Seek",
            Self::SetVolume { .. } => "SetVolume",
            Self::ToggleMute => "ToggleMute",
            Self::ToggleShuffle => "ToggleShuffle",
            Self::CycleRepeat => "CycleRepeat",
            Self::Enqueue { .. } => "Enqueue",
            Self::PlayQueued { .. } => "PlayQueued",
            Self::ToggleQueue => "ToggleQueue",
        })
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(
    tag = "page",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum HimnosView {
    #[default]
    Home,
    Search,
    Library,
    Hymnals,
    Liked,
    Collection {
        uri: String,
    },
    /// Una sección del inicio completa ("Ver todo").
    Section {
        id: String,
    },
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum HimnosFilter {
    #[default]
    All,
    Hymns,
    Choruses,
    Praise,
    Instrumental,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HimnosNav {
    pub view: HimnosView,
    pub can_back: bool,
    pub can_forward: bool,
    pub query: String,
    pub filter: HimnosFilter,
    pub queue_open: bool,
    pub enlarged: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum HimnosItemKind {
    #[default]
    Track,
    Album,
    Playlist,
}

/// Canción, álbum o playlist.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HimnosItem {
    pub uri: String,
    pub kind: HimnosItemKind,
    pub title: String,
    pub subtitle: String,
    pub album: String,
    /// Clave de la carátula para el protocolo `himnos-cover`.
    pub cover: Option<String>,
    pub duration_ms: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HimnosSection {
    pub id: String,
    pub title: String,
    pub items: Vec<HimnosItem>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum HimnosLoad {
    #[default]
    Idle,
    Loading,
    Ready,
    Failed,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HimnosPage {
    pub load: HimnosLoad,
    pub error: String,
    /// Cabecera de la colección abierta.
    pub header: Option<HimnosItem>,
    pub description: String,
    /// Spotify no entrega las canciones de esta playlist.
    pub restricted: bool,
    pub sections: Vec<HimnosSection>,
    pub has_more: bool,
    pub loading_more: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HimnosProfile {
    pub name: String,
    pub avatar: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HimnosLibrary {
    pub load: HimnosLoad,
    pub profile: Option<HimnosProfile>,
    pub playlists: Vec<HimnosItem>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum HimnosAudioStatus {
    #[default]
    Off,
    NeedsKey,
    Starting,
    NeedsPairing,
    Ready,
    Failed,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HimnosAudio {
    pub status: HimnosAudioStatus,
    pub message: String,
    pub device: String,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum HimnosRepeat {
    #[default]
    Off,
    All,
    One,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HimnosPlayer {
    pub track: Option<HimnosItem>,
    pub context: Option<String>,
    pub playing: bool,
    pub loading: bool,
    pub position_ms: u64,
    pub volume: u8,
    pub muted: bool,
    pub shuffle: bool,
    pub repeat: HimnosRepeat,
    pub queue: Vec<HimnosItem>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HimnosSnapshot {
    pub ready: bool,
    pub needs_client_id: bool,
    pub logged_in: bool,
    pub login_pending: bool,
    pub message: String,
    pub audio: HimnosAudio,
    pub nav: HimnosNav,
    pub library: HimnosLibrary,
    pub page: HimnosPage,
    pub player: HimnosPlayer,
    /// Canciones marcadas con "Me gusta".
    pub liked: BTreeMap<String, bool>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum HimnosEvent {
    State(Box<HimnosSnapshot>),
    NeedsClientId,
    ClientIdReady,
    AuthChanged {
        logged_in: bool,
        login_pending: bool,
        message: String,
    },
    LoginFinished {
        success: bool,
    },
    /// El emparejamiento del reproductor terminó fuera del notch.
    AudioPaired,
    AudioChanged {
        audio: HimnosAudio,
    },
    NavChanged {
        nav: HimnosNav,
    },
    LibraryChanged {
        library: HimnosLibrary,
    },
    PageChanged {
        page: Box<HimnosPage>,
    },
    PlayerChanged {
        player: Box<HimnosPlayer>,
    },
    Progress {
        position_ms: u64,
    },
    /// Niveles del visualizador, de graves a agudos, entre 0 y 100.
    Levels {
        bands: Vec<u8>,
    },
    LikedChanged {
        liked: BTreeMap<String, bool>,
    },
    Error {
        message: String,
    },
}

impl HimnosSnapshot {
    pub fn apply(&mut self, event: &HimnosEvent) {
        match event {
            HimnosEvent::State(snapshot) => self.clone_from(snapshot),
            HimnosEvent::NeedsClientId => self.needs_client_id = true,
            HimnosEvent::ClientIdReady => self.needs_client_id = false,
            HimnosEvent::AuthChanged {
                logged_in,
                login_pending,
                message,
            } => {
                self.ready = true;
                self.logged_in = *logged_in;
                self.login_pending = *login_pending;
                self.message.clone_from(message);
            }
            HimnosEvent::LoginFinished { .. } => self.login_pending = false,
            HimnosEvent::AudioPaired => {}
            HimnosEvent::AudioChanged { audio } => self.audio.clone_from(audio),
            HimnosEvent::NavChanged { nav } => self.nav.clone_from(nav),
            HimnosEvent::LibraryChanged { library } => self.library.clone_from(library),
            HimnosEvent::PageChanged { page } => self.page.clone_from(page),
            HimnosEvent::PlayerChanged { player } => self.player.clone_from(player),
            HimnosEvent::Progress { position_ms } => self.player.position_ms = *position_ms,
            HimnosEvent::Levels { .. } => {}
            HimnosEvent::LikedChanged { liked } => {
                self.liked
                    .extend(liked.iter().map(|(uri, liked)| (uri.clone(), *liked)));
            }
            HimnosEvent::Error { message } => {
                self.ready = true;
                self.message.clone_from(message);
            }
        }
    }
}
