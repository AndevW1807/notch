import { Component, computed, inject, input, linkedSignal } from '@angular/core';

import { HimnosIconComponent, type HimnosIcon } from './himnos-icon.component';
import { HimnosService } from './himnos.service';

/** Carátula decorativa servida por Rust; el texto contiguo describe el contenido. */
@Component({
  selector: 'app-himnos-cover',
  imports: [HimnosIconComponent],
  template: `
    @if (src(); as src) {
      <img
        [src]="src"
        alt=""
        loading="lazy"
        decoding="async"
        [class.loaded]="loaded()"
        (load)="loaded.set(true)"
        (error)="failed.set(true)"
      />
    } @else {
      <app-himnos-icon [name]="fallback()" />
    }
  `,
  styles: `
    :host {
      display: grid;
      flex: none;
      place-items: center;
      aspect-ratio: 1;
      overflow: hidden;
      border-radius: 6px;
      background: linear-gradient(135deg, #3a2333, #23253a);
      color: #c9b3c0;
    }
    img {
      display: block;
      width: 100%;
      height: 100%;
      object-fit: cover;
      opacity: 0;
      transition: opacity 280ms ease;
    }
    img.loaded {
      opacity: 1;
    }
  `,
})
export class HimnosCoverComponent {
  private readonly himnos = inject(HimnosService);
  readonly cover = input<string | null | undefined>(null);
  readonly fallback = input<HimnosIcon>('music');

  protected readonly failed = linkedSignal({ source: this.cover, computation: () => false });
  protected readonly loaded = linkedSignal({ source: this.cover, computation: () => false });
  protected readonly src = computed(() => {
    const cover = this.cover();
    return cover && !this.failed() ? this.himnos.coverUrl(cover) : '';
  });
}
