import { Component, inject, input } from '@angular/core';

import { HimnosIconComponent } from './himnos-icon.component';
import { HimnosService } from './himnos.service';

/** Estados de carga, vacío y error de la página, más el botón para cargar más. */
@Component({
  selector: 'app-himnos-status',
  imports: [HimnosIconComponent],
  template: `
    @switch (page().load) {
      @case ('loading') {
        <div class="skeleton" role="status">
          <span class="hm-sr">Cargando…</span>
          @for (slot of slots; track slot) {
            <span class="block"></span>
          }
        </div>
      }
      @case ('failed') {
        <div class="note" role="alert">
          <p>{{ page().error }}</p>
          <button type="button" class="hm-btn" (click)="himnos.run('reload')">Reintentar</button>
        </div>
      }
      @case ('ready') {
        @if (page().error) {
          <div class="warn" role="alert">
            <span>{{ page().error }}</span>
            <button type="button" class="hm-link" (click)="himnos.run('reload')">Reintentar</button>
          </div>
        }
        @if (empty() && !himnos.sections().length) {
          <div class="note" role="status">
            <app-himnos-icon name="music" />
            <p>{{ empty() }}</p>
          </div>
        }
        @if (page().hasMore) {
          <button
            type="button"
            class="hm-btn more"
            [disabled]="page().loadingMore"
            (click)="himnos.run('loadMore')"
          >
            {{ page().loadingMore ? 'Cargando…' : 'Cargar más' }}
          </button>
        }
      }
    }
  `,
  styles: `
    :host {
      display: contents;
    }
    .skeleton {
      display: grid;
      grid-template-columns: repeat(auto-fill, minmax(140px, 1fr));
      gap: 12px;
    }
    .block {
      position: relative;
      aspect-ratio: 3 / 4;
      overflow: hidden;
      border-radius: 10px;
      background: var(--hm-raised);
    }
    .block::after {
      content: '';
      position: absolute;
      inset: 0;
      background: linear-gradient(100deg, transparent 20%, rgb(255 255 255 / 7%), transparent 80%);
      transform: translateX(-100%);
      animation: shimmer 1.4s ease-in-out infinite;
    }
    .skeleton,
    .note,
    .warn {
      animation: motion-fade-in 240ms ease backwards;
    }
    .note {
      --icon: 32px;
      display: grid;
      justify-items: center;
      gap: 14px;
      padding: 48px 16px;
      color: var(--hm-muted);
      text-align: center;
    }
    .warn {
      display: flex;
      justify-content: space-between;
      gap: 12px;
      padding: 10px 14px;
      border-radius: 8px;
      background: #3a1c27;
    }
    .more {
      justify-self: center;
    }
    @keyframes shimmer {
      to {
        transform: translateX(100%);
      }
    }
  `,
})
export class HimnosStatusComponent {
  protected readonly himnos = inject(HimnosService);
  protected readonly page = this.himnos.page;
  protected readonly slots = [1, 2, 3, 4, 5];
  readonly empty = input('');
}
