import { Component, ElementRef, afterRenderEffect, input, signal, viewChild } from '@angular/core';

/** Nombre de la canción; si no cabe, pasa en marquesina. */
@Component({
  selector: 'app-himnos-title',
  template: `
    <span #viewport class="viewport">
      <span class="track" [class.scroll]="overflow()">
        <span class="label">{{ title() }}</span>
        @if (overflow()) {
          <span class="label" aria-hidden="true">{{ title() }}</span>
        }
      </span>
    </span>
  `,
  styles: `
    :host {
      display: block;
      min-width: 0;
      flex: 1 1 auto;
    }
    .viewport {
      display: block;
      overflow: hidden;
    }
    .track {
      display: flex;
      width: max-content;
      gap: 1.5em;
    }
    .label {
      display: block;
      font:
        600 12px/1 'Segoe UI',
        sans-serif;
      letter-spacing: 0.02em;
      white-space: nowrap;
    }
    .track.scroll {
      animation: title-scroll 9s linear infinite;
    }
    @keyframes title-scroll {
      to {
        translate: calc(-50% - 0.75em) 0;
      }
    }
    @media (prefers-reduced-motion: reduce) {
      .label {
        max-width: 100%;
        overflow: hidden;
        text-overflow: ellipsis;
      }
      .track.scroll {
        animation: none;
      }
    }
  `,
})
export class HimnosTitleComponent {
  readonly title = input.required<string>();
  private readonly viewport = viewChild<ElementRef<HTMLElement>>('viewport');
  protected readonly overflow = signal(false);

  constructor() {
    afterRenderEffect((onCleanup) => {
      this.title();
      const viewport = this.viewport()?.nativeElement;
      if (!viewport) {
        return;
      }
      const measure = () => {
        const label = viewport.querySelector('.label');
        this.overflow.set(!!label && label.scrollWidth > viewport.clientWidth + 1);
      };
      measure();
      const observer = new ResizeObserver(measure);
      observer.observe(viewport);
      onCleanup(() => observer.disconnect());
    });
  }
}
