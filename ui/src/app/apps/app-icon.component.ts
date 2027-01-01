import { Component, input } from '@angular/core';

import { HimnosLogoComponent } from '../modules/himnos/himnos-logo.component';
import type { ModuleInfo } from '../notch.models';

/** Icono decorativo de una app. Su tamaño lo fija quien lo usa. */
@Component({
  selector: 'app-icon',
  imports: [HimnosLogoComponent],
  host: { 'aria-hidden': 'true' },
  template: `
    @switch (app().id) {
      @case ('himnos') {
        <app-himnos-logo alt="" [markOnly]="true" />
      }
      @default {
        <span>{{ app().name.charAt(0) }}</span>
      }
    }
  `,
  styles: `
    :host {
      display: grid;
      flex: none;
      place-items: center;
      aspect-ratio: 1;
    }

    app-himnos-logo {
      width: 100%;
    }

    span {
      display: grid;
      place-items: center;
      width: 100%;
      height: 100%;
      border-radius: 25%;
      background: #3f3f46;
      font-weight: 600;
    }
  `,
})
export class AppIconComponent {
  readonly app = input.required<ModuleInfo>();
}
