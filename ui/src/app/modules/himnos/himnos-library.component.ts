import { Component, computed, inject } from '@angular/core';

import { HimnosShelfComponent } from './himnos-shelf.component';
import { HimnosStatusComponent } from './himnos-status.component';
import { HimnosService } from './himnos.service';

/** Biblioteca, himnarios y secciones ampliadas del inicio. */
@Component({
  selector: 'app-himnos-library',
  imports: [HimnosShelfComponent, HimnosStatusComponent],
  host: { class: 'hm-view' },
  template: `
    <h1>{{ title() }}</h1>
    @for (section of himnos.sections(); track section.id) {
      <app-himnos-shelf [section]="section" [heading]="grouped()" />
    }
    <app-himnos-status [empty]="empty()" />
  `,
})
export class HimnosLibraryComponent {
  protected readonly himnos = inject(HimnosService);
  protected readonly grouped = computed(() => this.himnos.view().page === 'library');
  protected readonly title = computed(() => {
    switch (this.himnos.view().page) {
      case 'library':
        return 'Tu biblioteca';
      case 'hymnals':
        return 'Himnarios';
      default:
        return this.himnos.page().sections[0]?.title ?? 'Ver todo';
    }
  });
  protected readonly empty = computed(() =>
    this.himnos.view().page === 'hymnals'
      ? 'Aquí aparecerán los álbumes que guardes en Spotify.'
      : 'Aquí todavía no hay nada.',
  );
}
