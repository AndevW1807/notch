import { Component, input, linkedSignal, output, signal } from '@angular/core';

import type { ModuleId } from '../notch.models';
import { AppsGridComponent, type GridFocus } from './apps-grid.component';
import { AppsManagerComponent } from './apps-manager.component';

/** Inicio del notch: alterna entre el cuadro de apps y su administración. */
@Component({
  selector: 'app-apps-home',
  imports: [AppsGridComponent, AppsManagerComponent],
  template: `
    @if (managing()) {
      <app-apps-manager
        animate.enter="motion-slide-in"
        animate.leave="motion-slide-out"
        (closed)="showGrid()"
      />
    } @else {
      <app-apps-grid
        [animate.enter]="moved() ? 'motion-slide-in' : ''"
        animate.leave="motion-slide-out"
        [focusOn]="focusOn()"
        (opened)="opened.emit($event)"
        (manage)="showManager()"
      />
    }
  `,
  styles: `
    :host {
      position: relative;
      display: block;
      height: 100%;
    }

    app-apps-grid,
    app-apps-manager {
      position: absolute;
      inset: 12px 14px;
      height: auto;
    }

    app-apps-grid {
      --slide: -28px;
    }

    app-apps-manager {
      --slide: 28px;
    }
  `,
})
export class AppsHomeComponent {
  /** App de la que se acaba de volver. */
  readonly returnTo = input<ModuleId | null>(null);
  readonly opened = output<ModuleId>();

  protected readonly managing = signal(false);
  protected readonly moved = signal(false);
  protected readonly focusOn = linkedSignal<GridFocus | null>(() => this.returnTo());

  protected showManager(): void {
    this.moved.set(true);
    this.managing.set(true);
  }

  protected showGrid(): void {
    this.focusOn.set('manage');
    this.managing.set(false);
  }
}
