import { Component, computed, input } from '@angular/core';

const COLORS = [
  '#3DDC6A',
  '#6BE04A',
  '#A6E033',
  '#D6DC2A',
  '#F0D02A',
  '#F0B429',
  '#F09428',
  '#F07828',
  '#F05A28',
  '#E84838',
  '#E03A58',
  '#D94B8A',
];

const REST = [28, 46, 34, 62, 40, 54, 32, 48, 36, 58, 30, 44];

/** Barras del visualizador. Angular solo pinta los niveles que llegan de Rust. */
@Component({
  selector: 'app-himnos-bars',
  template: `
    <span class="bars" aria-hidden="true">
      @for (bar of bars(); track $index) {
        <span class="bar" [style.height.%]="bar.height" [style.background]="bar.color"></span>
      }
    </span>
  `,
  styles: `
    :host {
      display: flex;
      flex: none;
      align-items: center;
      align-self: stretch;
      height: 100%;
    }
    .bars {
      display: flex;
      align-items: center;
      gap: 1.5px;
      height: 24px;
    }
    :host-context(.preview) .bars {
      height: 34px;
    }
    .bar {
      display: block;
      width: 2.5px;
      min-height: 3px;
      border-radius: 1px;
      transition: height 70ms linear;
    }
    @media (prefers-reduced-motion: reduce) {
      .bar {
        transition: none;
      }
    }
  `,
})
export class HimnosBarsComponent {
  readonly bands = input<readonly number[]>([]);

  protected readonly bars = computed(() => {
    const reduce =
      typeof matchMedia === 'function' && matchMedia('(prefers-reduced-motion: reduce)').matches;
    return COLORS.map((color, index) => {
      const level = reduce ? REST[index] : (this.bands()[index] ?? 0);
      return {
        color,
        height: Math.max(10, Math.min(100, level)),
      };
    });
  });
}
