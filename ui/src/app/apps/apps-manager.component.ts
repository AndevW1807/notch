import { Component, ElementRef, afterNextRender, inject, output, viewChild } from '@angular/core';

import { AppIconComponent } from './app-icon.component';
import { AppsService } from './apps.service';

@Component({
  selector: 'app-apps-manager',
  imports: [AppIconComponent],
  host: { '(keydown.escape)': 'closed.emit()' },
  template: `
    <header>
      <button
        #back
        type="button"
        class="action back"
        aria-label="Volver a las apps"
        title="Volver a las apps"
        (click)="closed.emit()"
      >
        <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M15 5l-7 7 7 7" /></svg>
      </button>
      <h1>Administrar apps</h1>
    </header>
    <p id="apps-hint">Las apps desactivadas se detienen y no consumen recursos.</p>

    <ul class="scroll" aria-describedby="apps-hint">
      @for (app of apps.all(); track app.id) {
        <li [style.--i]="$index">
          <app-icon [app]="app" [class.off]="!app.enabled" />
          <div class="text">
            <label [for]="'switch-' + app.id">{{ app.name }}</label>
            <span aria-live="polite">
              @if (apps.isChanging(app.id)) {
                {{ app.enabled ? 'Desactivando…' : 'Activando…' }}
              } @else {
                {{ app.enabled ? 'Activa' : 'Desactivada' }}
              }
            </span>
          </div>
          <button
            type="button"
            class="switch"
            role="switch"
            [id]="'switch-' + app.id"
            [attr.aria-label]="app.name"
            [attr.aria-checked]="app.enabled"
            [attr.aria-disabled]="apps.isChanging(app.id) || null"
            (click)="apps.toggle(app)"
          ></button>
        </li>
      }
    </ul>
  `,
  styleUrl: './apps-shared.css',
  styles: `
    .back {
      padding: 0;
    }

    li {
      display: flex;
      align-items: center;
      gap: 12px;
      padding: 10px 12px;
      border-radius: 14px;
      background: #232329;
    }

    li + li {
      margin-top: 8px;
    }

    app-icon {
      width: 36px;
      transition:
        opacity 220ms ease,
        filter 220ms ease,
        scale var(--t-enter) var(--spring-bouncy);
    }

    app-icon.off {
      opacity: 0.55;
      filter: grayscale(1);
      scale: 0.9;
    }

    .text {
      display: flex;
      flex: 1;
      flex-direction: column;
      min-width: 0;
    }

    label {
      font-size: 14px;
      font-weight: 600;
      cursor: pointer;
    }

    .text span {
      color: #c4c4cc;
      font-size: 12px;
    }

    .switch {
      position: relative;
      flex: none;
      width: 42px;
      height: 24px;
      padding: 0;
      border-radius: 999px;
      background: #7c7c88;
      transition:
        background-color 220ms ease,
        opacity var(--t-hover) ease;
    }

    .switch::after {
      content: '';
      position: absolute;
      top: 3px;
      left: 3px;
      width: 18px;
      height: 18px;
      border-radius: 999px;
      background: #fff;
      transition:
        transform var(--t-enter) var(--spring-bouncy),
        width var(--t-enter) var(--spring-bouncy);
    }

    .switch[aria-checked='true'] {
      background: #15803d;
    }

    .switch[aria-checked='true']::after {
      transform: translateX(18px);
    }

    /* El botón se estira al pulsarlo y mientras se aplica el cambio. */
    .switch:is(:active, [aria-disabled='true'])::after {
      width: 24px;
    }

    .switch[aria-checked='true']:is(:active, [aria-disabled='true'])::after {
      transform: translateX(12px);
    }

    .switch[aria-disabled='true'] {
      cursor: progress;
      opacity: 0.75;
    }
  `,
})
export class AppsManagerComponent {
  private readonly back = viewChild.required<ElementRef<HTMLButtonElement>>('back');

  protected readonly apps = inject(AppsService);
  readonly closed = output();

  constructor() {
    afterNextRender(() => this.back().nativeElement.focus({ preventScroll: true }));
  }
}
