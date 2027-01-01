import { Component, computed, inject, input } from '@angular/core';

import type { HimnosItem, HimnosSection } from '../../notch.models';
import { HimnosCoverComponent } from './himnos-cover.component';
import { HimnosIconComponent } from './himnos-icon.component';
import { HimnosService } from './himnos.service';

@Component({
  selector: 'app-himnos-card',
  imports: [HimnosCoverComponent, HimnosIconComponent],
  host: { '[class.current]': 'current()' },
  template: `
    <div class="art">
      <app-himnos-cover [cover]="item().cover" />
      <button
        type="button"
        class="hm-play"
        [attr.aria-label]="(playing() ? 'Pausar ' : 'Reproducir ') + item().title"
        (click)="himnos.play(section(), item(), index())"
      >
        <app-himnos-icon [name]="playing() ? 'pause' : 'play'" motion="hm-swap" />
      </button>
    </div>
    <button type="button" class="open" (click)="himnos.open(section(), item(), index())">
      <span class="title hm-clip">{{ item().title }}</span>
      <span class="subtitle">{{ item().subtitle }}</span>
    </button>
  `,
  styles: `
    :host {
      position: relative;
      display: grid;
      gap: 10px;
      align-content: start;
      min-width: 0;
      padding: 10px;
      border: 1px solid var(--hm-line);
      border-radius: 10px;
      background: var(--hm-surface);
      transition:
        background-color var(--t-hover) ease,
        border-color var(--t-hover) ease,
        transform var(--t-enter) var(--spring);
    }
    :host(:hover),
    :host(:focus-within) {
      border-color: rgb(255 255 255 / 14%);
      background: var(--hm-raised);
    }
    :host(:hover) {
      transform: translateY(-3px);
    }
    :host(:has(.open:active)) {
      transform: scale(0.97);
      transition-duration: var(--t-press);
    }
    .art {
      position: relative;
    }
    app-himnos-cover {
      --icon: 32px;
      width: 100%;
    }
    .hm-play {
      position: absolute;
      right: 8px;
      bottom: 8px;
      z-index: 2;
      opacity: 0;
      translate: 0 8px;
    }
    :host(:hover) .hm-play,
    :host(:focus-within) .hm-play,
    :host(.current) .hm-play {
      opacity: 1;
      translate: 0 0;
    }
    .open {
      --press: 1;
      min-width: 0;
      text-align: left;
    }
    .open::after {
      content: '';
      position: absolute;
      inset: 0;
      border-radius: 10px;
    }
    .open:focus-visible {
      outline: none;
    }
    .open:focus-visible::after {
      outline: 2px solid #fff;
    }
    .title {
      font-weight: 600;
    }
    :host(.current) .title {
      color: var(--hm-pink);
    }
    .subtitle {
      display: -webkit-box;
      min-height: 2.8em;
      overflow: hidden;
      color: var(--hm-muted);
      font-size: 12px;
      -webkit-box-orient: vertical;
      -webkit-line-clamp: 2;
    }
  `,
})
export class HimnosCardComponent {
  protected readonly himnos = inject(HimnosService);
  readonly item = input.required<HimnosItem>();
  readonly section = input.required<HimnosSection>();
  readonly index = input.required<number>();

  protected readonly current = computed(() => this.himnos.isCurrent(this.item()));
  protected readonly playing = computed(() => this.current() && this.himnos.player().playing);
}
