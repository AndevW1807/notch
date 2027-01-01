import { Component, ElementRef, afterNextRender, inject, input, output } from '@angular/core';

import type { ModuleId } from '../notch.models';
import { AppIconComponent } from './app-icon.component';
import { AppsService } from './apps.service';

/** Control que recibe el foco al volver al cuadro de apps. */
export type GridFocus = ModuleId | 'manage';

@Component({
  selector: 'app-apps-grid',
  imports: [AppIconComponent],
  template: `
    <header>
      <h1>Apps</h1>
      @if (apps.enabled().length > 0) {
        <button type="button" class="action" data-focus="manage" (click)="manage.emit()">
          <svg viewBox="0 0 24 24" aria-hidden="true">
            <path d="M4 7h10M18 7h2M4 17h2M10 17h10" />
            <circle cx="16" cy="7" r="2" />
            <circle cx="8" cy="17" r="2" />
          </svg>
          Administrar
        </button>
      }
    </header>

    @if (apps.enabled().length > 0) {
      <nav class="scroll" aria-label="Apps activas">
        <ul>
          @for (app of apps.enabled(); track app.id) {
            <li [style.--i]="$index">
              <button
                type="button"
                class="tile"
                [attr.data-focus]="app.id"
                (click)="opened.emit(app.id)"
              >
                <app-icon [app]="app" />
                <span>{{ app.name }}</span>
              </button>
            </li>
          }
        </ul>
      </nav>
    } @else if (apps.loaded()) {
      <div class="empty">
        <strong>No hay apps activas</strong>
        <p>Activa alguna para verla aquí.</p>
        <button type="button" class="action" data-focus="manage" (click)="manage.emit()">
          Administrar apps
        </button>
      </div>
    }
  `,
  styleUrl: './apps-shared.css',
  styles: `
    ul {
      display: grid;
      grid-template-columns: repeat(auto-fill, minmax(84px, 1fr));
      gap: 8px;
    }

    .tile {
      display: flex;
      flex-direction: column;
      align-items: center;
      gap: 8px;
      width: 100%;
      padding: 12px 6px 10px;
      border-radius: 14px;
      background: #232329;
      font-weight: 600;
      transition:
        background-color var(--t-hover) ease,
        translate var(--t-enter) var(--spring-bouncy),
        scale var(--t-enter) var(--spring-bouncy);
    }

    .tile:hover {
      background: #32323a;
      translate: 0 -3px;
    }

    .tile:active {
      scale: 0.94;
      transition-duration: var(--t-press);
    }

    app-icon {
      width: 44px;
      transition: scale var(--t-enter) var(--spring-bouncy);
    }

    .tile:hover app-icon {
      scale: 1.08;
    }

    .tile span {
      max-width: 100%;
      overflow: hidden;
      text-overflow: ellipsis;
      white-space: nowrap;
    }

    .empty {
      display: flex;
      flex: 1;
      flex-direction: column;
      align-items: center;
      justify-content: center;
      gap: 4px;
      text-align: center;
      animation: motion-rise var(--t-enter) var(--spring) 80ms backwards;
    }

    .empty strong {
      font-size: 14px;
    }

    .empty .action {
      margin-top: 10px;
    }
  `,
})
export class AppsGridComponent {
  private readonly host = inject<ElementRef<HTMLElement>>(ElementRef);

  protected readonly apps = inject(AppsService);
  readonly focusOn = input<GridFocus | null>(null);
  readonly opened = output<ModuleId>();
  readonly manage = output();

  constructor() {
    afterNextRender(() => {
      const target = this.focusOn();
      if (!target) {
        return;
      }
      const root = this.host.nativeElement;
      const control =
        root.querySelector<HTMLElement>(`[data-focus="${target}"]`) ??
        root.querySelector<HTMLElement>('[data-focus="manage"]');
      control?.focus({ preventScroll: true });
    });
  }
}
