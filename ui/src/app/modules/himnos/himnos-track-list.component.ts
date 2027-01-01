import { Component, computed, inject, input } from '@angular/core';

import type { HimnosSection } from '../../notch.models';
import { HimnosCoverComponent } from './himnos-cover.component';
import { HimnosIconComponent } from './himnos-icon.component';
import { HimnosTimePipe } from './himnos-time.pipe';
import { HimnosService } from './himnos.service';

@Component({
  selector: 'app-himnos-track-list',
  imports: [HimnosCoverComponent, HimnosIconComponent, HimnosTimePipe],
  host: { '[class.compact]': 'compact()' },
  template: `
    <ol class="hm-stagger" [attr.aria-label]="section().title">
      @for (item of items(); track $index) {
        @let current = item.uri === himnos.playingUri();
        @let playing = current && himnos.player().playing;
        @let liked = !!himnos.liked()[item.uri];
        <li [class.current]="current" [attr.aria-current]="current ? 'true' : null">
          <button
            type="button"
            class="main"
            [attr.aria-label]="
              (playing ? 'Pausar ' : 'Reproducir ') + item.title + ', ' + item.subtitle
            "
            (click)="himnos.play(section(), item, $index)"
          >
            <span class="num">
              <span class="n">{{ $index + 1 }}</span>
              <app-himnos-icon [name]="playing ? 'pause' : 'play'" />
            </span>
            @if (!compact()) {
              <app-himnos-cover [cover]="item.cover" />
            }
            <span class="text">
              <span class="title hm-clip">{{ item.title }}</span>
              <span class="sub hm-clip">{{ item.subtitle }}</span>
            </span>
            @if (!compact()) {
              <span class="sub album hm-clip">{{ item.album }}</span>
            }
          </button>
          <button
            type="button"
            class="hm-icon-btn extra"
            title="Añadir a la cola"
            [attr.aria-label]="'Añadir ' + item.title + ' a la cola'"
            (click)="himnos.send({ action: 'enqueue', uri: item.uri })"
          >
            <app-himnos-icon name="add" />
          </button>
          <button
            type="button"
            class="hm-icon-btn"
            [class.on]="liked"
            [class.extra]="!liked"
            [attr.aria-pressed]="liked"
            [attr.aria-label]="'Me gusta: ' + item.title"
            (click)="himnos.toggleLike(item.uri)"
          >
            <app-himnos-icon
              [name]="liked ? 'heartFill' : 'heart'"
              [motion]="liked && himnos.toggledLike() === item.uri ? 'hm-bump' : ''"
            />
          </button>
          <span class="time">{{ item.durationMs | himnosTime }}</span>
        </li>
      }
    </ol>
  `,
  styles: `
    :host {
      display: block;
    }
    li {
      display: flex;
      align-items: center;
      gap: 4px;
      padding: 0 10px 0 4px;
      border-radius: 8px;
      transition: background-color var(--t-hover) ease;
    }
    li:hover,
    li:focus-within {
      background: var(--hm-raised);
    }
    .main {
      --press: 0.99;
      display: flex;
      flex: 1;
      align-items: center;
      gap: 12px;
      min-width: 0;
      padding: 7px 4px;
      border-radius: 6px;
      text-align: left;
    }
    .num {
      --icon: 14px;
      display: grid;
      flex: none;
      place-items: center;
      width: 26px;
      color: var(--hm-muted);
      font-variant-numeric: tabular-nums;
    }
    .num > * {
      grid-area: 1 / 1;
      transition:
        opacity var(--t-hover) ease,
        scale var(--t-enter) var(--spring-bouncy);
    }
    .num app-himnos-icon {
      opacity: 0;
      scale: 0.6;
    }
    li:is(:hover, :focus-within, .current) .n {
      opacity: 0;
    }
    li:is(:hover, :focus-within, .current) .num app-himnos-icon {
      opacity: 1;
      scale: 1;
    }
    app-himnos-cover {
      width: 40px;
    }
    .text {
      flex: 3;
      min-width: 0;
    }
    .album {
      flex: 2;
      min-width: 0;
    }
    .title {
      font-weight: 600;
    }
    li.current .title,
    li.current .num {
      color: var(--hm-pink);
    }
    .sub,
    .time {
      color: var(--hm-muted);
      font-size: 12px;
    }
    .time {
      width: 40px;
      text-align: right;
      font-variant-numeric: tabular-nums;
    }
    .hm-icon-btn {
      --icon: 16px;
    }
    li:not(:hover, :focus-within) .extra {
      opacity: 0;
      translate: 6px 0;
    }
  `,
})
export class HimnosTrackListComponent {
  protected readonly himnos = inject(HimnosService);
  readonly section = input.required<HimnosSection>();
  readonly compact = input(false);
  readonly limit = input<number>();

  protected readonly items = computed(() => this.section().items.slice(0, this.limit()));
}
