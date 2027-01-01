export type NotchState = 'idle' | 'preview' | 'expanded';

export type ModuleId = 'himnos';

export interface ModuleInfo {
  id: ModuleId;
  name: string;
  enabled: boolean;
}

export type HimnosView =
  | { page: 'home' | 'search' | 'library' | 'hymnals' | 'liked' }
  | { page: 'collection'; uri: string }
  | { page: 'section'; id: string };

export type HimnosFilter = 'all' | 'hymns' | 'choruses' | 'praise' | 'instrumental';
export type HimnosLoad = 'idle' | 'loading' | 'ready' | 'failed';
export type HimnosRepeat = 'off' | 'all' | 'one';
export type HimnosAudioStatus =
  'off' | 'needsKey' | 'starting' | 'needsPairing' | 'ready' | 'failed';

export type HimnosAction =
  | 'sync'
  | 'login'
  | 'logout'
  | 'dismissMessage'
  | 'toggleEnlarged'
  | 'retryAudio'
  | 'openAudioKeyPage'
  | 'openSpotifyApp'
  | 'back'
  | 'forward'
  | 'reload'
  | 'loadMore'
  | 'togglePlay'
  | 'next'
  | 'previous'
  | 'toggleMute'
  | 'toggleShuffle'
  | 'cycleRepeat'
  | 'toggleQueue';

export type HimnosCommand =
  | { action: HimnosAction }
  | { action: 'setClientId'; clientId: string }
  | { action: 'setAudioKey'; key: string }
  | { action: 'navigate'; view: HimnosView }
  | { action: 'search'; query: string }
  | { action: 'setFilter'; filter: HimnosFilter }
  | { action: 'setLiked'; uri: string; liked: boolean }
  | { action: 'openInSpotify' | 'playUri' | 'enqueue'; uri: string }
  | { action: 'playSection'; section: string; index: number }
  | { action: 'seek'; positionMs: number }
  | { action: 'setVolume'; volume: number }
  | { action: 'playQueued'; index: number };

export interface HimnosItem {
  uri: string;
  kind: 'track' | 'album' | 'playlist';
  title: string;
  subtitle: string;
  album: string;
  cover: string | null;
  durationMs: number;
}

export interface HimnosSection {
  id: string;
  title: string;
  items: HimnosItem[];
}

export interface HimnosNav {
  view: HimnosView;
  canBack: boolean;
  canForward: boolean;
  query: string;
  filter: HimnosFilter;
  queueOpen: boolean;
  enlarged: boolean;
}

export interface HimnosPage {
  load: HimnosLoad;
  error: string;
  header: HimnosItem | null;
  description: string;
  restricted: boolean;
  sections: HimnosSection[];
  hasMore: boolean;
  loadingMore: boolean;
}

export interface HimnosLibrary {
  load: HimnosLoad;
  profile: { name: string; avatar: string | null } | null;
  playlists: HimnosItem[];
}

export interface HimnosAudio {
  status: HimnosAudioStatus;
  message: string;
  device: string;
}

export interface HimnosPlayer {
  track: HimnosItem | null;
  context: string | null;
  playing: boolean;
  loading: boolean;
  positionMs: number;
  volume: number;
  muted: boolean;
  shuffle: boolean;
  repeat: HimnosRepeat;
  queue: HimnosItem[];
}

export interface HimnosState {
  ready: boolean;
  needsClientId: boolean;
  loggedIn: boolean;
  loginPending: boolean;
  message: string;
  audio: HimnosAudio;
  nav: HimnosNav;
  library: HimnosLibrary;
  page: HimnosPage;
  player: HimnosPlayer;
  liked: Record<string, boolean>;
}

export type HimnosEvent =
  | ({ kind: 'state' } & HimnosState)
  | { kind: 'needsClientId' | 'clientIdReady' | 'audioPaired' }
  | { kind: 'authChanged'; loggedIn: boolean; loginPending: boolean; message: string }
  | { kind: 'loginFinished'; success: boolean }
  | { kind: 'audioChanged'; audio: HimnosAudio }
  | { kind: 'navChanged'; nav: HimnosNav }
  | { kind: 'libraryChanged'; library: HimnosLibrary }
  | { kind: 'pageChanged'; page: HimnosPage }
  | { kind: 'playerChanged'; player: HimnosPlayer }
  | { kind: 'progress'; positionMs: number }
  | { kind: 'levels'; bands: number[] }
  | { kind: 'likedChanged'; liked: Record<string, boolean> }
  | { kind: 'error'; message: string };

export type NotchCommand =
  | { type: 'sync' }
  | { type: 'setNotchState'; state: NotchState }
  | { type: 'hideTemporarily' }
  | { type: 'show' }
  | { type: 'quit' }
  | { type: 'openModule'; module: ModuleId }
  | { type: 'closeModule' }
  | { type: 'setModuleEnabled'; module: ModuleId; enabled: boolean }
  | ({ type: 'himnos' } & HimnosCommand);

export type NotchEvent =
  | { type: 'notchStateChanged'; state: NotchState }
  | { type: 'layoutChanged'; width: number; height: number }
  | { type: 'visibilityChanged'; visible: boolean }
  | { type: 'clockUpdated'; time: string }
  | { type: 'activeModuleChanged'; module: ModuleId | null }
  | { type: 'modulesChanged'; modules: ModuleInfo[] }
  | ({ type: 'himnos' } & HimnosEvent);
