import { Component, computed, inject } from '@angular/core';

import type { HimnosFilter } from '../../notch.models';
import { HimnosCoverComponent } from './himnos-cover.component';
import { HimnosShelfComponent } from './himnos-shelf.component';
import { HimnosStatusComponent } from './himnos-status.component';
import { HimnosService } from './himnos.service';

const FILTERS: { id: HimnosFilter; label: string }[] = [
  { id: 'all', label: 'Todo' },
  { id: 'hymns', label: 'Himnos' },
  { id: 'choruses', label: 'Coros' },
  { id: 'praise', label: 'Alabanzas' },
  { id: 'instrumental', label: 'Instrumental' },
];

@Component({
  selector: 'app-himnos-home',
  imports: [HimnosCoverComponent, HimnosShelfComponent, HimnosStatusComponent],
  host: { class: 'hm-view' },
  template: `
    <h1 class="hm-sr">Inicio</h1>
    <div class="filters" role="group" aria-label="Filtrar el inicio">
      @for (filter of filters; track filter.id) {
        <button
          type="button"
          class="chip"
          [attr.aria-pressed]="himnos.nav().filter === filter.id"
          (click)="himnos.send({ action: 'setFilter', filter: filter.id })"
        >
          {{ filter.label }}
        </button>
      }
    </div>

    @for (section of himnos.sections(); track section.id) {
      @if (section.id === 'recent') {
        <section [attr.aria-label]="section.title">
          <div class="hm-head">
            <h2>{{ section.title }}</h2>
          </div>
          <ul class="tiles hm-stagger">
            @for (item of section.items.slice(0, 8); track item.uri) {
              <li>
                <button
                  type="button"
                  class="tile"
                  [class.current]="item.uri === himnos.playingUri()"
                  (click)="himnos.play(section, item, $index)"
                >
                  <app-himnos-cover [cover]="item.cover" />
                  <span class="text">
                    <span class="title hm-clip">{{ item.title }}</span>
                    <span class="sub hm-clip">{{ item.subtitle }}</span>
                  </span>
                </button>
              </li>
            }
          </ul>
        </section>
      } @else {
        <app-himnos-shelf [section]="section" [preview]="true" />
      }
    }

    <app-himnos-status [empty]="empty()" />
  `,
  styles: `
    .filters {
      display: flex;
      flex-wrap: wrap;
      gap: 8px;
    }
    .chip {
      height: 30px;
      padding: 0 14px;
      border-radius: 999px;
      background: var(--hm-raised);
      font-size: 12px;
      font-weight: 600;
    }
    .chip:hover {
      background: var(--hm-hover);
    }
    .chip {
      --press: 0.92;
    }
    .chip[aria-pressed='true'] {
      background: var(--hm-accent);
    }
    .tiles {
      display: grid;
      grid-template-columns: repeat(auto-fill, minmax(190px, 1fr));
      gap: 10px;
    }
    .tile {
      display: flex;
      align-items: center;
      gap: 10px;
      width: 100%;
      padding: 6px 10px 6px 6px;
      border: 1px solid var(--hm-line);
      border-radius: 8px;
      background: var(--hm-raised);
      text-align: left;
    }
    .tile:hover {
      background: var(--hm-hover);
      translate: 0 -2px;
    }
    .tile app-himnos-cover {
      width: 44px;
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
  `,
})
export class HimnosHomeComponent {
  protected readonly himnos = inject(HimnosService);
  protected readonly filters = FILTERS;
  protected readonly empty = computed(() =>
    this.himnos.nav().filter === 'all'
      ? 'Todavía no hay actividad en tu cuenta. Busca algo para escuchar.'
      : 'No encontramos resultados para este filtro.',
  );
}
