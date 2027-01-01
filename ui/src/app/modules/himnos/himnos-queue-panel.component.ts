import { Component, inject } from '@angular/core';

import { HimnosCoverComponent } from './himnos-cover.component';
import { HimnosIconComponent } from './himnos-icon.component';
import { HimnosService } from './himnos.service';

@Component({
  selector: 'app-himnos-queue-panel',
  imports: [HimnosCoverComponent, HimnosIconComponent],
  host: { role: 'complementary', 'aria-label': 'Cola de reproducción' },
  template: `
    <header>
      <h2>Cola</h2>
      <button
        type="button"
        class="hm-icon-btn"
        aria-label="Cerrar la cola"
        (click)="himnos.run('toggleQueue')"
      >
        <app-himnos-icon name="close" />
      </button>
    </header>
    <div class="body hm-scroll">
      @if (player().track; as track) {
        <h3>Sonando ahora</h3>
        <div class="row current">
          <app-himnos-cover [cover]="track.cover" />
          <span class="text">
            <span class="title hm-clip">{{ track.title }}</span>
            <span class="sub hm-clip">{{ track.subtitle }}</span>
          </span>
        </div>
      }
      <h3>A continuación</h3>
      <ol class="hm-stagger">
        @for (item of player().queue; track $index) {
          <li>
            <button
              type="button"
              class="row"
              [attr.aria-label]="'Reproducir ' + item.title"
              (click)="himnos.send({ action: 'playQueued', index: $index })"
            >
              <app-himnos-cover [cover]="item.cover" />
              <span class="text">
                <span class="title hm-clip">{{ item.title || 'Canción' }}</span>
                <span class="sub hm-clip">{{ item.subtitle }}</span>
              </span>
            </button>
          </li>
        } @empty {
          <li class="sub empty">No hay más canciones en la cola.</li>
        }
      </ol>
    </div>
  `,
  styles: `
    :host {
      display: flex;
      flex-direction: column;
      min-height: 0;
      border-radius: 10px;
      background: var(--hm-surface);
    }
    header {
      display: flex;
      align-items: center;
      justify-content: space-between;
      padding: 10px 10px 4px 16px;
    }
    .body {
      flex: 1;
      padding: 0 8px 12px;
    }
    h3 {
      padding: 12px 8px 6px;
      color: var(--hm-muted);
      font-size: 12px;
    }
    .row {
      --press: 0.97;
      display: flex;
      align-items: center;
      gap: 10px;
      width: 100%;
      padding: 6px 8px;
      border-radius: 8px;
      text-align: left;
    }
    button.row:hover {
      background: var(--hm-raised);
    }
    app-himnos-cover {
      width: 40px;
    }
    .text {
      min-width: 0;
    }
    .title {
      font-weight: 600;
    }
    .current .title {
      color: var(--hm-pink);
    }
    .sub {
      color: var(--hm-muted);
      font-size: 12px;
    }
    .empty {
      padding: 4px 8px;
    }
  `,
})
export class HimnosQueuePanelComponent {
  protected readonly himnos = inject(HimnosService);
  protected readonly player = this.himnos.player;
}
