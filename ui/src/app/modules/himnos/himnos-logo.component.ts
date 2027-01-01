import { NgOptimizedImage } from '@angular/common';
import { Component, input } from '@angular/core';

/** Muestra el logo recortando el margen transparente de la imagen. */
@Component({
  selector: 'app-himnos-logo',
  imports: [NgOptimizedImage],
  host: {
    '[class.mark]': 'markOnly()',
  },
  template: `
    <img ngSrc="assets/himnos/logo.webp" width="512" height="512" [alt]="alt()" [priority]="true" />
  `,
  styles: `
    :host {
      position: relative;
      display: block;
      flex: none;
      aspect-ratio: 280 / 330;
      overflow: hidden;
    }

    img {
      position: absolute;
      left: -41.43%;
      top: -27.27%;
      width: 182.86%;
      height: auto;
      max-width: none;
    }

    :host(.mark) {
      aspect-ratio: 1;
    }

    :host(.mark) img {
      left: -52.4%;
      top: -35.2%;
      width: 204.8%;
    }
  `,
})
export class HimnosLogoComponent {
  readonly alt = input('Himnos');
  readonly markOnly = input(false);
}
