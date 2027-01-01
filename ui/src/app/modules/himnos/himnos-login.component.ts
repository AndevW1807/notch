import { Component, inject } from '@angular/core';
import { FormField, FormRoot, form, required } from '@angular/forms/signals';

import { HimnosLogoComponent } from './himnos-logo.component';
import { HimnosService } from './himnos.service';

@Component({
  selector: 'app-himnos-login',
  imports: [FormField, FormRoot, HimnosLogoComponent],
  template: `
    <div class="card" [class.compact]="state().needsClientId">
      <app-himnos-logo class="logo" />
      <h1>Inicia sesión</h1>
      <p class="lead">El inicio de sesión se realiza de forma segura en tu navegador web.</p>

      @if (state().needsClientId) {
        <form [formRoot]="clientIdForm">
          <label for="himnos-client-id">Client ID</label>
          <div class="row">
            <input
              id="himnos-client-id"
              type="text"
              autocomplete="off"
              spellcheck="false"
              placeholder="Pega el Client ID"
              [formField]="clientIdForm.clientId"
            />
            <button type="submit">Guardar</button>
          </div>
        </form>
      }

      <button
        type="button"
        class="primary login"
        [disabled]="state().needsClientId"
        (click)="himnos.login()"
      >
        {{
          state().loginPending ? 'Volver a abrir el navegador' : 'Iniciar sesión en el navegador'
        }}
        <svg viewBox="0 0 24 24" aria-hidden="true">
          <path d="M14 4h6v6M20 4l-9 9M18 14v5a1 1 0 0 1-1 1H5a1 1 0 0 1-1-1V7a1 1 0 0 1 1-1h5" />
        </svg>
      </button>

      <p class="status">Se abrirá una nueva pestaña en tu navegador para completar el proceso.</p>
      <p class="status message" role="status">{{ himnos.loginMessage() }}</p>
    </div>
  `,
  styleUrls: ['./himnos-shared.css', './himnos-login.component.css'],
})
export class HimnosLoginComponent {
  protected readonly himnos = inject(HimnosService);
  protected readonly state = this.himnos.state;

  protected readonly clientIdForm = form(
    this.himnos.clientIdDraft,
    (path) => required(path.clientId),
    {
      submission: {
        action: async () => {
          await this.himnos.saveClientId(this.himnos.clientIdDraft().clientId);
        },
      },
    },
  );
}
