import { Component, computed, inject } from '@angular/core';

import { HimnosShelfComponent } from './himnos-shelf.component';
import { HimnosStatusComponent } from './himnos-status.component';
import { HimnosTrackListComponent } from './himnos-track-list.component';
import { HimnosService } from './himnos.service';

@Component({
  selector: 'app-himnos-search',
  imports: [HimnosShelfComponent, HimnosStatusComponent, HimnosTrackListComponent],
  host: { class: 'hm-view' },
  template: `
    <h1>Buscar</h1>
    @for (section of himnos.sections(); track section.id) {
      @if (section.id === 'tracks') {
        <section>
          <div class="hm-head">
            <h2>{{ section.title }}</h2>
          </div>
          <app-himnos-track-list [section]="section" />
        </section>
      } @else {
        <app-himnos-shelf [section]="section" />
      }
    }
    <app-himnos-status [empty]="empty()" />
  `,
})
export class HimnosSearchComponent {
  protected readonly himnos = inject(HimnosService);
  protected readonly empty = computed(() => {
    const query = this.himnos.nav().query.trim();
    return query
      ? `No hay resultados para «${query}».`
      : 'Escribe en el buscador para encontrar canciones, álbumes y playlists.';
  });
}
