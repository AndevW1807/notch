import { Component, DestroyRef, computed, inject, linkedSignal, signal } from '@angular/core';
import type { UnlistenFn } from '@tauri-apps/api/event';

import { AppsHomeComponent } from './apps/apps-home.component';
import { AppsService } from './apps/apps.service';
import { HimnosComponent } from './modules/himnos/himnos.component';
import { HimnosBarsComponent } from './modules/himnos/himnos-bars.component';
import { HimnosCoverComponent } from './modules/himnos/himnos-cover.component';
import { HimnosService } from './modules/himnos/himnos.service';
import { HimnosTitleComponent } from './modules/himnos/himnos-title.component';
import { RelojComponent } from './modules/reloj/reloj.component';
import { NotchBridge } from './notch-bridge.service';
import type { ModuleId, NotchCommand, NotchEvent, NotchState } from './notch.models';

interface Size {
  width: number;
  height: number;
}

/** Espacio que ocupan el margen, la cápsula y el borde alrededor del contenido. */
const CHROME: Size = { width: 10, height: 58 };
const PREFETCH_DELAY = 1500;
const FLUSH_LIMIT = 100;

@Component({
  selector: 'app-notch-shell',
  imports: [
    RelojComponent,
    HimnosComponent,
    HimnosCoverComponent,
    HimnosTitleComponent,
    HimnosBarsComponent,
    AppsHomeComponent,
  ],
  templateUrl: './notch-shell.component.html',
  styleUrl: './notch-shell.component.css',
})
export class NotchShellComponent {
  private readonly destroyRef = inject(DestroyRef);
  private readonly bridge = inject(NotchBridge);
  private readonly apps = inject(AppsService);
  private readonly himnos = inject(HimnosService);
  private unlisten?: UnlistenFn;
  private pending: NotchEvent[] = [];
  private frame = 0;
  private fallback: ReturnType<typeof setTimeout> | undefined;

  readonly state = signal<NotchState>('idle');
  readonly visible = signal(true);
  readonly time = signal('--:--');
  readonly activeModule = signal<ModuleId | null>(null);
  readonly returnTo = signal<ModuleId | null>(null);

  readonly layout = signal<Size>({ width: 420, height: 36 });
  readonly closing = signal(false);
  /** El primer estado llega sin animación. */
  readonly instant = signal(true);
  private readonly idle = signal(false);

  readonly expanded = computed(() => this.visible() && this.state() === 'expanded');
  readonly showHimnos = computed(() => this.expanded() && this.activeModule() === 'himnos');
  readonly prefetchHimnos = computed(() => this.idle() && this.apps.isEnabled('himnos'));
  /** Canción en curso, solo mientras Himnos suena de verdad. */
  readonly nowPlaying = computed(() => {
    const player = this.himnos.player();
    return this.apps.isEnabled('himnos') && player.playing ? player.track : null;
  });
  readonly split = computed(() => this.visible() && !this.expanded() && this.nowPlaying() !== null);
  readonly levels = this.himnos.levels;

  /** Cada vista conserva su tamaño mientras sale, para que no se deforme. */
  readonly homeSize = this.viewSize(() => this.expanded() && this.activeModule() === null, {
    width: 410,
    height: 222,
  });
  readonly moduleSize = this.viewSize(() => this.expanded() && this.activeModule() !== null, {
    width: 470,
    height: 502,
  });

  constructor() {
    void this.bindEvents();
    const prefetch = setTimeout(() => this.idle.set(true), PREFETCH_DELAY);
    this.destroyRef.onDestroy(() => {
      clearTimeout(prefetch);
      this.cancelFlush();
      this.unlisten?.();
    });
  }

  onPointerEnter(): void {
    if (this.state() === 'idle') {
      void this.send({ type: 'setNotchState', state: 'preview' });
    }
  }

  onPointerLeave(): void {
    if (this.state() === 'preview') {
      void this.send({ type: 'setNotchState', state: 'idle' });
    }
  }

  onActivate(): void {
    const next: NotchState = this.state() === 'expanded' ? 'idle' : 'expanded';
    void this.send({ type: 'setNotchState', state: next });
  }

  onBackdropClick(): void {
    if (this.visible()) {
      void this.send({ type: 'hideTemporarily' });
    }
  }

  onReveal(): void {
    void this.send({ type: 'show' });
  }

  openModule(module: ModuleId): void {
    void this.send({ type: 'openModule', module });
  }

  onCoverOpen(): void {
    void this.openHimnos();
  }

  private async openHimnos(): Promise<void> {
    await this.send({ type: 'openModule', module: 'himnos' });
    await this.send({ type: 'setNotchState', state: 'expanded' });
  }

  closeModule(): void {
    void this.send({ type: 'closeModule' });
  }

  private viewSize(active: () => boolean, initial: Size) {
    return linkedSignal<{ active: boolean; layout: Size }, Size>({
      source: () => ({ active: active(), layout: this.layout() }),
      computation: ({ active, layout }, previous) =>
        active
          ? { width: layout.width - CHROME.width, height: layout.height - CHROME.height }
          : (previous?.value ?? initial),
    });
  }

  private async bindEvents(): Promise<void> {
    this.unlisten = await this.bridge.listen((event) => this.receive(event));
    await this.send({ type: 'sync' });
  }

  /** Aplica juntos los eventos de un mismo cambio para animarlos a la vez. */
  private receive(event: NotchEvent): void {
    if (event.type === 'himnos') {
      if (this.pending.some((queued) => queued.type === 'modulesChanged')) {
        this.flush();
      }
      this.himnos.apply(event);
      return;
    }
    this.pending.push(event);
    if (this.pending.length === 1) {
      this.frame = requestAnimationFrame(() => this.flush());
      this.fallback = setTimeout(() => this.flush(), FLUSH_LIMIT);
    }
  }

  private cancelFlush(): void {
    cancelAnimationFrame(this.frame);
    clearTimeout(this.fallback);
  }

  private flush(): void {
    this.cancelFlush();
    const events = this.pending;
    this.pending = [];
    const before = this.layout();
    const wasExpanded = this.expanded();
    for (const event of events) {
      this.apply(event);
    }
    const after = this.layout();
    if (before.width !== after.width || before.height !== after.height) {
      this.closing.set(after.width * after.height < before.width * before.height);
    } else if (wasExpanded !== this.expanded()) {
      this.closing.set(wasExpanded);
    }
    if (this.instant() && events.some((event) => event.type === 'notchStateChanged')) {
      setTimeout(() => this.instant.set(false), 50);
    }
  }

  private apply(event: NotchEvent): void {
    switch (event.type) {
      case 'notchStateChanged':
        this.state.set(event.state);
        if (event.state !== 'expanded') {
          this.returnTo.set(null);
        }
        break;
      case 'layoutChanged':
        this.layout.set({ width: event.width, height: event.height });
        break;
      case 'visibilityChanged':
        this.visible.set(event.visible);
        break;
      case 'clockUpdated':
        this.time.set(event.time);
        break;
      case 'activeModuleChanged':
        this.returnTo.set(event.module ? null : this.activeModule());
        this.activeModule.set(event.module);
        break;
      case 'modulesChanged':
        this.apps.apply(event.modules);
        if (!this.apps.isEnabled('himnos')) {
          this.himnos.reset();
        }
        break;
    }
  }

  private send(command: NotchCommand): Promise<void> {
    return this.bridge.send(command);
  }
}
