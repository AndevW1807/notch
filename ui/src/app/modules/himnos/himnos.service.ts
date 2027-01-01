import { Service, computed, inject, signal } from '@angular/core';

import { NotchBridge } from '../../notch-bridge.service';
import type {
  HimnosAction,
  HimnosCommand,
  HimnosEvent,
  HimnosItem,
  HimnosSection,
  HimnosState,
  HimnosView,
} from '../../notch.models';

const NAV_WAIT = 50;

const INITIAL_STATE: HimnosState = {
  ready: false,
  needsClientId: false,
  loggedIn: false,
  loginPending: false,
  message: '',
  audio: { status: 'off', message: '', device: '' },
  nav: {
    view: { page: 'home' },
    canBack: false,
    canForward: false,
    query: '',
    filter: 'all',
    queueOpen: false,
    enlarged: false,
  },
  library: { load: 'idle', profile: null, playlists: [] },
  page: {
    load: 'idle',
    error: '',
    header: null,
    description: '',
    restricted: false,
    sections: [],
    hasMore: false,
    loadingMore: false,
  },
  player: {
    track: null,
    context: null,
    playing: false,
    loading: false,
    positionMs: 0,
    volume: 0,
    muted: false,
    shuffle: false,
    repeat: 'off',
    queue: [],
  },
  liked: {},
};

/** Conserva el estado de Himnos aunque su vista se destruya al ocultar el notch. */
@Service()
export class HimnosService {
  private readonly bridge = inject(NotchBridge);
  private readonly current = signal(INITIAL_STATE);
  private pendingNav: HimnosState['nav'] | null = null;
  private navTimer: ReturnType<typeof setTimeout> | undefined;

  readonly state = this.current.asReadonly();
  readonly loginMessage = computed(() => {
    const { message } = this.current();
    return message === 'Inicia sesión con Spotify.' ? '' : message;
  });

  readonly nav = computed(() => this.current().nav);
  readonly view = computed(() => this.nav().view, {
    equal: (a, b) => JSON.stringify(a) === JSON.stringify(b),
  });
  readonly page = computed(() => this.current().page);
  readonly library = computed(() => this.current().library);
  readonly audio = computed(() => this.current().audio);
  readonly player = computed(() => this.current().player);
  readonly position = signal(0);
  readonly levels = signal<readonly number[]>([]);
  readonly liked = computed(() => this.current().liked);
  readonly playingUri = computed(() => this.player().track?.uri ?? null);
  readonly sections = computed(() =>
    this.page().sections.filter((section) => section.items.length > 0),
  );

  /** Borradores de los campos, para no perderlos al ocultar el notch. */
  readonly clientIdDraft = signal({ clientId: '' });
  readonly audioKeyDraft = signal({ key: '' });
  readonly searchDraft = signal({ query: '' });

  saveClientId(clientId: string): Promise<void> {
    return this.send({ action: 'setClientId', clientId });
  }

  login(): Promise<void> {
    return this.send({ action: 'login' });
  }

  run(action: HimnosAction): Promise<void> {
    return this.send({ action });
  }

  go(view: HimnosView): void {
    void this.send({ action: 'navigate', view });
  }

  coverUrl(key: string): string {
    return this.bridge.assetUrl(key, 'himnos-cover');
  }

  /** Abre una colección o reproduce una canción dentro de su lista. */
  open(section: HimnosSection, item: HimnosItem, index: number): void {
    if (item.kind === 'track') {
      this.play(section, item, index);
    } else {
      this.go({ page: 'collection', uri: item.uri });
    }
  }

  play(section: HimnosSection, item: HimnosItem, index: number): void {
    if (this.isCurrent(item)) {
      void this.run('togglePlay');
    } else if (item.kind === 'track') {
      void this.send({ action: 'playSection', section: section.id, index });
    } else {
      void this.send({ action: 'playUri', uri: item.uri });
    }
  }

  isCurrent(item: HimnosItem): boolean {
    return item.uri === (item.kind === 'track' ? this.playingUri() : this.player().context);
  }

  /** Última canción marcada a mano: solo su corazón rebota. */
  readonly toggledLike = signal<string | null>(null);

  toggleLike(uri: string): void {
    this.toggledLike.set(uri);
    void this.send({ action: 'setLiked', uri, liked: !this.liked()[uri] });
  }

  apply(event: HimnosEvent): void {
    // Al navegar, la vista y su contenido llegan por separado. Se aplican juntos
    // para que la página nueva no muestre por un instante el contenido anterior.
    if (
      event.kind === 'navChanged' &&
      JSON.stringify(event.nav.view) !== JSON.stringify(this.current().nav.view)
    ) {
      clearTimeout(this.navTimer);
      this.pendingNav = event.nav;
      this.navTimer = setTimeout(() => this.flushNav(), NAV_WAIT);
      return;
    }
    if (event.kind === 'pageChanged' && this.pendingNav) {
      const nav = this.takeNav();
      this.patch({ nav, page: event.page });
      return;
    }
    this.flushNav();

    switch (event.kind) {
      case 'state': {
        const { ready, needsClientId, loggedIn, loginPending, message } = event;
        const { audio, nav, library, page, player, liked } = event;
        this.current.set({
          ready,
          needsClientId,
          loggedIn,
          loginPending,
          message,
          audio,
          nav,
          library,
          page,
          player,
          liked,
        });
        this.position.set(player.positionMs);
        this.searchDraft.set({ query: nav.query });
        break;
      }
      case 'needsClientId':
        this.patch({ needsClientId: true });
        break;
      case 'clientIdReady':
        this.patch({ needsClientId: false });
        this.clientIdDraft.set({ clientId: '' });
        break;
      case 'authChanged': {
        const { loggedIn, loginPending, message } = event;
        this.patch({ ready: true, loggedIn, loginPending, message });
        break;
      }
      case 'loginFinished':
        this.patch({ loginPending: false });
        break;
      case 'audioChanged':
        this.patch({ audio: event.audio });
        break;
      case 'navChanged':
        this.patch({ nav: event.nav });
        break;
      case 'libraryChanged':
        this.patch({ library: event.library });
        break;
      case 'pageChanged':
        this.patch({ page: event.page });
        break;
      case 'playerChanged':
        this.patch({ player: event.player });
        this.position.set(event.player.positionMs);
        if (!event.player.playing) {
          this.levels.set([]);
        }
        break;
      case 'progress':
        this.position.set(event.positionMs);
        break;
      case 'levels':
        this.levels.set(event.bands);
        break;
      case 'likedChanged':
        this.patch({ liked: { ...this.current().liked, ...event.liked } });
        break;
      case 'error':
        this.patch({ ready: true, message: event.message });
        break;
    }
  }

  /** Descarta todo lo que se conserva cuando Himnos se desactiva. */
  reset(): void {
    this.takeNav();
    this.current.set(INITIAL_STATE);
    this.position.set(0);
    this.levels.set([]);
    this.toggledLike.set(null);
    this.clientIdDraft.set({ clientId: '' });
    this.audioKeyDraft.set({ key: '' });
    this.searchDraft.set({ query: '' });
  }

  send(command: HimnosCommand): Promise<void> {
    return this.bridge.send({ type: 'himnos', ...command });
  }

  private takeNav(): HimnosState['nav'] {
    clearTimeout(this.navTimer);
    const nav = this.pendingNav ?? this.current().nav;
    this.pendingNav = null;
    return nav;
  }

  private flushNav(): void {
    if (this.pendingNav) {
      this.patch({ nav: this.takeNav() });
    }
  }

  private patch(change: Partial<HimnosState>): void {
    this.current.update((state) => ({ ...state, ...change }));
  }
}
