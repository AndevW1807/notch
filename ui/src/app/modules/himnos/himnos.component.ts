import { Component, ElementRef, afterNextRender, inject, output, viewChild } from '@angular/core';

import { HimnosAppComponent } from './himnos-app.component';
import { HimnosLoginComponent } from './himnos-login.component';
import { HimnosService } from './himnos.service';

@Component({
  selector: 'app-himnos',
  imports: [HimnosLoginComponent, HimnosAppComponent],
  host: {
    role: 'region',
    'aria-label': 'Himnos',
  },
  template: `
    @if (state().ready && state().loggedIn) {
      <app-himnos-app (closed)="closed.emit()" (collapsed)="collapsed.emit()" />
    } @else {
      <div class="welcome">
        <header>
          <button #back type="button" (click)="closed.emit()">
            <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M15 5l-7 7 7 7" /></svg>
            Volver
          </button>
        </header>

        @if (state().ready) {
          <app-himnos-login />
        } @else {
          <p class="status loading" role="status">Conectando con Spotify…</p>
        }
      </div>
    }
  `,
  styleUrls: ['./himnos-shared.css', './himnos.component.css'],
})
export class HimnosComponent {
  private readonly back = viewChild<ElementRef<HTMLButtonElement>>('back');

  protected readonly state = inject(HimnosService).state;
  readonly closed = output();
  readonly collapsed = output();

  constructor() {
    afterNextRender(() => this.back()?.nativeElement.focus({ preventScroll: true }));
  }
}
