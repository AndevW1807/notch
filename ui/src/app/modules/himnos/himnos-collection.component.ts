import { Component, computed, inject } from '@angular/core';

import { HimnosCoverComponent } from './himnos-cover.component';
import { HimnosIconComponent } from './himnos-icon.component';
import { HimnosStatusComponent } from './himnos-status.component';
import { HimnosTrackListComponent } from './himnos-track-list.component';
import { HimnosService } from './himnos.service';

/** Detalle de una playlist o un álbum. */
@Component({
  selector: 'app-himnos-collection',
  imports: [
    HimnosCoverComponent,
    HimnosIconComponent,
    HimnosStatusComponent,
    HimnosTrackListComponent,
  ],
  host: { class: 'hm-view' },
  template: `
    @if (page().header; as header) {
      <header>
        <app-himnos-cover [cover]="header.cover" />
        <div class="info">
          <p class="kind">{{ header.kind === 'album' ? page().description : 'Playlist' }}</p>
          <h1>{{ header.title }}</h1>
          @if (header.kind === 'playlist' && page().description) {
            <p class="hm-muted desc">{{ page().description }}</p>
          }
          <p class="owner">{{ header.subtitle }}</p>
          <div class="actions">
            <button
              type="button"
              class="hm-play"
              [attr.aria-label]="(playing() ? 'Pausar ' : 'Reproducir ') + header.title"
              (click)="toggle(header.uri)"
            >
              <app-himnos-icon [name]="playing() ? 'pause' : 'play'" motion="hm-swap" />
            </button>
            <button
              type="button"
              class="hm-btn"
              (click)="himnos.send({ action: 'openInSpotify', uri: header.uri })"
            >
              <app-himnos-icon name="external" /> Abrir en Spotify
            </button>
          </div>
        </div>
      </header>
      @if (page().restricted) {
        <p class="notice" role="note">
          Spotify solo comparte la lista de canciones de tus propias playlists o de las
          colaborativas. Puedes reproducir esta playlist completa o verla en Spotify.
        </p>
      } @else if (tracks(); as tracks) {
        <app-himnos-track-list [section]="tracks" [compact]="header.kind === 'album'" />
      }
    }
    <app-himnos-status [empty]="page().restricted ? '' : 'Esta lista no tiene canciones.'" />
  `,
  styles: `
    header {
      display: flex;
      align-items: flex-end;
      gap: 22px;
    }
    app-himnos-cover {
      --icon: 48px;
      width: 168px;
      border-radius: 10px;
      box-shadow: 0 12px 32px rgb(0 0 0 / 45%);
      animation: motion-pop-in 420ms var(--spring) backwards;
    }
    .info {
      --slide: -16px;
      animation: motion-slide-in var(--t-enter) var(--spring) 60ms backwards;
      display: grid;
      gap: 6px;
      min-width: 0;
    }
    .kind {
      font-size: 12px;
      font-weight: 600;
    }
    h1 {
      font-size: 32px;
      line-height: 1.15;
      overflow-wrap: anywhere;
    }
    .desc {
      display: -webkit-box;
      overflow: hidden;
      -webkit-box-orient: vertical;
      -webkit-line-clamp: 2;
    }
    .owner {
      font-weight: 600;
    }
    .actions {
      display: flex;
      align-items: center;
      gap: 14px;
      margin-top: 8px;
    }
    .hm-play {
      --icon: 22px;
      width: 48px;
      height: 48px;
    }
    .notice {
      max-width: 560px;
      padding: 14px 16px;
      border: 1px solid var(--hm-line);
      border-radius: 10px;
      background: var(--hm-raised);
      color: var(--hm-muted);
    }
  `,
})
export class HimnosCollectionComponent {
  protected readonly himnos = inject(HimnosService);
  protected readonly page = this.himnos.page;
  protected readonly tracks = computed(() => this.himnos.sections()[0]);
  private readonly current = computed(
    () => this.page().header?.uri === this.himnos.player().context,
  );
  protected readonly playing = computed(() => this.current() && this.himnos.player().playing);

  protected toggle(uri: string): void {
    if (this.current()) {
      void this.himnos.run('togglePlay');
    } else {
      void this.himnos.send({ action: 'playUri', uri });
    }
  }
}
