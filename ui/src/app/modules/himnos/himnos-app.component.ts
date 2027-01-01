import {
  Component,
  ElementRef,
  afterNextRender,
  computed,
  effect,
  inject,
  output,
  viewChild,
} from '@angular/core';

import { HimnosAudioSetupComponent } from './himnos-audio-setup.component';
import { HimnosCollectionComponent } from './himnos-collection.component';
import { HimnosHomeComponent } from './himnos-home.component';
import { HimnosIconComponent } from './himnos-icon.component';
import { HimnosLibraryComponent } from './himnos-library.component';
import { HimnosLikedComponent } from './himnos-liked.component';
import { HimnosPlayerBarComponent } from './himnos-player-bar.component';
import { HimnosQueuePanelComponent } from './himnos-queue-panel.component';
import { HimnosSearchComponent } from './himnos-search.component';
import { HimnosSidebarComponent } from './himnos-sidebar.component';
import { HimnosTopbarComponent } from './himnos-topbar.component';
import { HimnosService } from './himnos.service';

@Component({
  selector: 'app-himnos-app',
  imports: [
    HimnosAudioSetupComponent,
    HimnosCollectionComponent,
    HimnosHomeComponent,
    HimnosIconComponent,
    HimnosLibraryComponent,
    HimnosLikedComponent,
    HimnosPlayerBarComponent,
    HimnosQueuePanelComponent,
    HimnosSearchComponent,
    HimnosSidebarComponent,
    HimnosTopbarComponent,
  ],
  host: {
    class: 'hm',
    '[class.with-queue]': 'himnos.nav().queueOpen',
    '(keydown)': 'onKey($event)',
  },
  template: `
    <app-himnos-sidebar />
    <app-himnos-topbar (closed)="closed.emit()" (collapsed)="collapsed.emit()" />
    <main #main class="hm-scroll" tabindex="-1">
      <app-himnos-audio-setup />
      <div class="page">
        @for (view of pages(); track view.key) {
          @switch (view.page) {
            @case ('home') {
              <app-himnos-home />
            }
            @case ('search') {
              <app-himnos-search />
            }
            @case ('liked') {
              <app-himnos-liked />
            }
            @case ('collection') {
              <app-himnos-collection />
            }
            @default {
              <app-himnos-library />
            }
          }
        }
      </div>
    </main>
    <div class="drawer">
      @if (himnos.nav().queueOpen) {
        <app-himnos-queue-panel animate.enter="queue-in" animate.leave="queue-out" />
      }
    </div>
    <app-himnos-player-bar />
    <div class="toast-area" role="status">
      @if (himnos.state().message; as message) {
        <div class="toast" animate.enter="motion-rise" animate.leave="motion-sink">
          <span>{{ message }}</span>
          <button
            type="button"
            class="hm-icon-btn"
            aria-label="Cerrar aviso"
            (click)="himnos.run('dismissMessage')"
          >
            <app-himnos-icon name="close" />
          </button>
        </div>
      }
    </div>
  `,
  styles: `
    :host {
      position: relative;
      display: grid;
      grid-template: 56px minmax(0, 1fr) auto / 220px minmax(0, 1fr) 0px;
      height: 100%;
      background: var(--hm-bg);
      animation: motion-fade-in 240ms ease backwards;
      transition: grid-template-columns var(--t-close) var(--ease-close);
    }
    :host(.with-queue) {
      grid-template-columns: 220px minmax(0, 1fr) 270px;
      transition-duration: var(--t-enter);
    }
    app-himnos-sidebar {
      grid-row: 1 / 3;
    }
    app-himnos-topbar {
      grid-area: 1 / 2 / 2 / -1;
    }
    app-himnos-player-bar {
      grid-area: 3 / 1 / 4 / -1;
    }
    main {
      grid-area: 2 / 2;
      min-height: 0;
      border-radius: 10px 0 0;
      background:
        linear-gradient(#2a1824, var(--hm-surface) 260px) local,
        var(--hm-surface);
      outline: none;
    }
    .drawer {
      grid-area: 2 / 3;
      min-width: 0;
      min-height: 0;
      overflow: hidden;
    }
    app-himnos-queue-panel {
      width: 262px;
      height: 100%;
      margin-left: 8px;
    }
    .queue-in {
      animation: motion-slide-in var(--t-enter) var(--spring) backwards;
      --slide: 120px;
    }
    .queue-out {
      --slide: 120px;
      pointer-events: none;
      animation: motion-slide-out var(--t-close) var(--ease-close) forwards;
    }
    .page {
      padding: 18px 20px 28px;
    }
    .toast-area {
      position: absolute;
      bottom: 98px;
      left: 50%;
      z-index: 20;
      transform: translateX(-50%);
    }
    .toast {
      --rise: 20px;
      display: flex;
      align-items: center;
      gap: 10px;
      width: max-content;
      max-width: 520px;
      padding: 6px 8px 6px 16px;
      border-radius: 10px;
      background: #3a3d4b;
      box-shadow: 0 10px 28px rgb(0 0 0 / 50%);
    }
  `,
})
export class HimnosAppComponent {
  protected readonly himnos = inject(HimnosService);
  /** Recrea la página en cada navegación para repetir su entrada. */
  protected readonly pages = computed(() => {
    const view = this.himnos.view();
    return [{ page: view.page, key: JSON.stringify(view) }];
  });
  readonly closed = output();
  readonly collapsed = output();

  private readonly main = viewChild.required<ElementRef<HTMLElement>>('main');
  private readonly topbar = viewChild.required(HimnosTopbarComponent);

  constructor() {
    afterNextRender(() => {
      if (this.himnos.view().page !== 'search') {
        this.main().nativeElement.focus({ preventScroll: true });
      }
    });
    effect(() => {
      const view = this.himnos.view();
      const main = this.main().nativeElement;
      main.scrollTop = 0;
      // Si el control pulsado desaparece con la página, el foco vuelve al contenido.
      if (view.page !== 'search' && main.contains(document.activeElement)) {
        main.focus({ preventScroll: true });
      }
    });
  }

  protected onKey(event: KeyboardEvent): void {
    const typing = event.target instanceof HTMLInputElement;
    if (event.altKey && event.key === 'ArrowLeft') {
      void this.himnos.run('back');
    } else if (event.altKey && event.key === 'ArrowRight') {
      void this.himnos.run('forward');
    } else if (event.ctrlKey && event.key.toLowerCase() === 'k') {
      this.topbar().focusSearch();
    } else if (event.key === ' ' && !typing && !(event.target instanceof HTMLButtonElement)) {
      void this.himnos.run('togglePlay');
    } else if (event.key === 'Escape' && !typing) {
      this.collapsed.emit();
    } else {
      return;
    }
    event.preventDefault();
  }
}
