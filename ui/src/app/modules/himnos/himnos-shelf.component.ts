import { Component, computed, inject, input } from '@angular/core';

import type { HimnosSection } from '../../notch.models';
import { HimnosCardComponent } from './himnos-card.component';
import { HimnosService } from './himnos.service';

/** Fila de tarjetas: una sola línea con "Ver todo" o la cuadrícula completa. */
@Component({
  selector: 'app-himnos-shelf',
  imports: [HimnosCardComponent],
  template: `
    <section [attr.aria-label]="section().title">
      @if (heading()) {
        <div class="hm-head">
          <h2>{{ section().title }}</h2>
          @if (preview()) {
            <button
              type="button"
              class="hm-link"
              [attr.aria-label]="'Ver todo: ' + section().title"
              (click)="himnos.go({ page: 'section', id: section().id })"
            >
              Ver todo
            </button>
          }
        </div>
      }
      <div class="hm-grid" [class.row]="preview()">
        @for (item of items(); track $index) {
          <app-himnos-card [item]="item" [section]="section()" [index]="$index" />
        }
      </div>
    </section>
  `,
  styles: `
    :host {
      display: block;
      min-width: 0;
    }
    .row {
      grid-template-columns: none;
      grid-auto-flow: column;
      grid-auto-columns: 150px;
      margin: -4px;
      padding: 4px 4px 10px;
      overflow-x: auto;
      scrollbar-width: thin;
      scrollbar-color: #3a3d4b transparent;
    }
  `,
})
export class HimnosShelfComponent {
  protected readonly himnos = inject(HimnosService);
  readonly section = input.required<HimnosSection>();
  readonly preview = input(false);
  readonly heading = input(true);

  protected readonly items = computed(() =>
    this.preview() ? this.section().items.slice(0, 12) : this.section().items,
  );
}
