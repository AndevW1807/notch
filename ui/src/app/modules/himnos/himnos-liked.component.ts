import { Component, computed, inject } from '@angular/core';

import { HimnosIconComponent } from './himnos-icon.component';
import { HimnosStatusComponent } from './himnos-status.component';
import { HimnosTrackListComponent } from './himnos-track-list.component';
import { HimnosService } from './himnos.service';

@Component({
  selector: 'app-himnos-liked',
  imports: [HimnosIconComponent, HimnosStatusComponent, HimnosTrackListComponent],
  host: { class: 'hm-view' },
  template: `
    <header>
      <span class="badge"><app-himnos-icon name="heartFill" /></span>
      <div>
        <h1>Me gusta</h1>
        <p class="hm-muted">Tus canciones guardadas</p>
      </div>
      @if (tracks(); as tracks) {
        <button
          type="button"
          class="hm-play"
          aria-label="Reproducir Me gusta"
          (click)="himnos.send({ action: 'playSection', section: tracks.id, index: 0 })"
        >
          <app-himnos-icon name="play" />
        </button>
      }
    </header>
    @if (tracks(); as tracks) {
      <app-himnos-track-list [section]="tracks" />
    }
    <app-himnos-status empty="Marca canciones con el corazón para guardarlas aquí." />
  `,
  styles: `
    header {
      display: flex;
      align-items: center;
      gap: 18px;
    }
    .badge {
      --icon: 48px;
      display: grid;
      place-items: center;
      width: 120px;
      height: 120px;
      border-radius: 10px;
      background: linear-gradient(135deg, #5b2a86, #d9264b);
      animation: motion-pop-in 420ms var(--spring-bouncy) backwards;
    }
    h1 {
      font-size: 32px;
    }
    .hm-play {
      --icon: 22px;
      width: 48px;
      height: 48px;
      margin-left: auto;
    }
  `,
})
export class HimnosLikedComponent {
  protected readonly himnos = inject(HimnosService);
  protected readonly tracks = computed(() => this.himnos.sections()[0]);
}
