import { Component, DestroyRef, inject, signal } from '@angular/core';
import { invoke } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';

import { RelojComponent } from './modules/reloj/reloj.component';
import type { NotchCommand, NotchEvent, NotchState } from './notch.models';

@Component({
  selector: 'app-notch-shell',
  imports: [RelojComponent],
  templateUrl: './notch-shell.component.html',
  styleUrl: './notch-shell.component.css',
})
export class NotchShellComponent {
  private readonly destroyRef = inject(DestroyRef);
  private unlisten?: UnlistenFn;

  readonly state = signal<NotchState>('idle');
  readonly visible = signal(true);
  readonly time = signal('--:--');

  constructor() {
    if (isTauriRuntime()) {
      void this.bindEvents();
    }
    this.destroyRef.onDestroy(() => {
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

  private async bindEvents(): Promise<void> {
    this.unlisten = await listen<NotchEvent>('notch-event', (event) => {
      const payload = event.payload;
      if (payload.type === 'notchStateChanged') {
        this.state.set(payload.state);
      }
      if (payload.type === 'visibilityChanged') {
        this.visible.set(payload.visible);
      }
      if (payload.type === 'clockUpdated') {
        this.time.set(payload.time);
      }
    });
  }

  private async send(command: NotchCommand): Promise<void> {
    if (!isTauriRuntime()) {
      return;
    }
    await invoke('dispatch', { command });
  }
}

function isTauriRuntime(): boolean {
  return typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;
}
