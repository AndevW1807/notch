import { Component, computed, input, linkedSignal } from '@angular/core';

const ICONS = {
  home: { d: 'M3 11l9-8 9 8v9a1 1 0 0 1-1 1h-5v-6H9v6H4a1 1 0 0 1-1-1z' },
  search: { d: 'M11 4a7 7 0 1 0 0 14 7 7 0 0 0 0-14zM20 20l-4-4' },
  library: { d: 'M5 4v16M10 4v16M14.5 5l5 15' },
  book: { d: 'M4 5a2 2 0 0 1 2-2h13v16H6a2 2 0 0 0-2 2zM4 21V5M12 7v7M9.5 9.5h5' },
  heart: { d: 'M12 20s-8-4.8-8-10.5A4.5 4.5 0 0 1 12 7a4.5 4.5 0 0 1 8 2.5C20 15.2 12 20 12 20z' },
  heartFill: {
    d: 'M12 20s-8-4.8-8-10.5A4.5 4.5 0 0 1 12 7a4.5 4.5 0 0 1 8 2.5C20 15.2 12 20 12 20z',
    fill: true,
  },
  back: { d: 'M15 5l-7 7 7 7' },
  forward: { d: 'M9 5l7 7-7 7' },
  up: { d: 'M5 15l7-7 7 7' },
  grid: { d: 'M4 4h6v6H4zM14 4h6v6h-6zM4 14h6v6H4zM14 14h6v6h-6z' },
  close: { d: 'M6 6l12 12M18 6L6 18' },
  play: { d: 'M7 4.5v15l13-7.5z', fill: true },
  pause: { d: 'M6 4h4v16H6zM14 4h4v16h-4z', fill: true },
  next: { d: 'M5 5v14l11-7zM17 5h2.5v14H17z', fill: true },
  previous: { d: 'M19 5v14L8 12zM4.5 5H7v14H4.5z', fill: true },
  shuffle: { d: 'M3 7h3c5 0 7 10 12 10h3M3 17h3c5 0 7-10 12-10h3M18 4l3 3-3 3M18 14l3 3-3 3' },
  repeat: { d: 'M4 11V9a3 3 0 0 1 3-3h13M17 3l3 3-3 3M20 13v2a3 3 0 0 1-3 3H4M7 21l-3-3 3-3' },
  repeatOne: {
    d: 'M4 11V9a3 3 0 0 1 3-3h13M17 3l3 3-3 3M20 13v2a3 3 0 0 1-3 3H4M7 21l-3-3 3-3M11 10.5l1.5-1v5',
  },
  queue: { d: 'M4 6h16M4 12h16M4 18h9M17 15l4 3-4 3z' },
  add: { d: 'M4 6h12M4 12h12M4 18h7M18 14v8M14 18h8' },
  volume: { d: 'M4 9h4l5-4v14l-5-4H4zM16.5 8.5a5 5 0 0 1 0 7M19 6a8.5 8.5 0 0 1 0 12' },
  mute: { d: 'M4 9h4l5-4v14l-5-4H4zM17 9.5l5 5M22 9.5l-5 5' },
  expand: { d: 'M4 9V4h5M20 9V4h-5M4 15v5h5M20 15v5h-5' },
  shrink: { d: 'M9 4v5H4M15 4v5h5M9 20v-5H4M15 20v-5h5' },
  music: {
    d: 'M9 18V5l11-2v13M9 18a3 3 0 1 1-6 0 3 3 0 0 1 6 0zM20 16a3 3 0 1 1-6 0 3 3 0 0 1 6 0z',
  },
  external: { d: 'M14 4h6v6M20 4l-9 9M18 14v5a1 1 0 0 1-1 1H5a1 1 0 0 1-1-1V7a1 1 0 0 1 1-1h5' },
  clock: { d: 'M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18zM12 7v5l3 2' },
  logout: { d: 'M10 4H5v16h5M15 8l4 4-4 4M19 12H9' },
  user: { d: 'M12 4a4 4 0 1 0 0 8 4 4 0 0 0 0-8zM4 21a8 8 0 0 1 16 0' },
  speaker: { d: 'M6 3h12v18H6zM12 11a3 3 0 1 0 0 6 3 3 0 0 0 0-6zM12 7h.01' },
} satisfies Record<string, { d: string; fill?: boolean }>;

export type HimnosIcon = keyof typeof ICONS;

@Component({
  selector: 'app-himnos-icon',
  host: { 'aria-hidden': 'true' },
  template: `
    @for (key of keys(); track key) {
      <svg viewBox="0 0 24 24" [class.fill]="icon().fill" [class]="changed() ? motion() : ''">
        <path [attr.d]="icon().d" />
      </svg>
    }
  `,
  styles: `
    :host {
      display: inline-block;
      flex: none;
      width: var(--icon, 18px);
      height: var(--icon, 18px);
    }
    svg {
      display: block;
      width: 100%;
      height: 100%;
      fill: none;
      stroke: currentColor;
      stroke-width: 2;
      stroke-linecap: round;
      stroke-linejoin: round;
    }
    svg.fill {
      fill: currentColor;
      stroke-width: 1;
    }
  `,
})
export class HimnosIconComponent {
  readonly name = input.required<HimnosIcon>();
  /** Clase de animación que se aplica cuando el icono cambia. */
  readonly motion = input('');
  protected readonly keys = computed(() => [this.name()]);
  protected readonly changed = linkedSignal<HimnosIcon, boolean>({
    source: this.name,
    computation: (_, previous) => previous !== undefined,
  });
  protected readonly icon = computed<{ d: string; fill?: boolean }>(() => ICONS[this.name()]);
}
