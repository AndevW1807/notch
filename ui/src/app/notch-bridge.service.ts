import { Service } from '@angular/core';
import { convertFileSrc, invoke } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';

import type { NotchCommand, NotchEvent } from './notch.models';

@Service()
export class NotchBridge {
  private readonly available = typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;

  /** URL local de un recurso servido por Rust mediante un protocolo propio. */
  assetUrl(key: string, scheme: string): string {
    return this.available ? convertFileSrc(key, scheme) : '';
  }

  async send(command: NotchCommand): Promise<void> {
    if (this.available) {
      await invoke('dispatch', { command });
    }
  }

  async listen(handler: (event: NotchEvent) => void): Promise<UnlistenFn | undefined> {
    if (!this.available) {
      return undefined;
    }
    return listen<NotchEvent>('notch-event', (event) => handler(event.payload));
  }
}
