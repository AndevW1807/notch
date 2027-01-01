import { Component, computed, inject, signal } from '@angular/core';
import { FormField, FormRoot, form, required } from '@angular/forms/signals';

import { HimnosIconComponent } from './himnos-icon.component';
import { HimnosService } from './himnos.service';

/** Configuración inicial de Spotify Soloist, el reproductor de audio. */
@Component({
  selector: 'app-himnos-audio-setup',
  imports: [FormField, FormRoot, HimnosIconComponent],
  template: `
    @if (audio().status !== 'ready' && audio().status !== 'off') {
      <section
        aria-label="Configuración del reproductor"
        animate.enter="motion-rise"
        animate.leave="motion-sink"
      >
        <app-himnos-icon class="lead" name="speaker" />
        <div class="content">
          @if (askKey()) {
            <h2>Activa el reproductor</h2>
            <p class="hm-muted">
              Himnos usa Spotify Soloist para reproducir audio. Genera tu clave en el panel de
              Spotify y pégala aquí. Himnos descargará Soloist desde Spotify.
            </p>
            @if (audio().status === 'failed') {
              <p class="error" role="alert">{{ audio().message }}</p>
            }
            <form [formRoot]="keyForm">
              <input
                type="password"
                autocomplete="off"
                spellcheck="false"
                aria-label="Clave de Spotify Soloist"
                placeholder="Pega tu clave de Soloist"
                [formField]="keyForm.key"
              />
              <button type="submit" class="hm-btn accent">Activar</button>
              <button type="button" class="hm-btn" (click)="himnos.run('openAudioKeyPage')">
                <app-himnos-icon name="external" /> Obtener clave
              </button>
              @if (audio().status === 'failed') {
                <button type="button" class="hm-btn" (click)="retry()">Reintentar</button>
              }
            </form>
          } @else if (audio().status === 'starting') {
            <p role="status">{{ audio().message }}</p>
          } @else if (audio().status === 'needsPairing') {
            <h2>Vincula el reproductor</h2>
            <p class="hm-muted" role="status">
              Abre la app de Spotify en este equipo, pon una canción, pulsa el icono de dispositivos
              y elige «{{ audio().device }}». Solo hace falta una vez. También sirve un móvil en la
              misma red; el reproductor web no detecta dispositivos nuevos.
            </p>
            <p class="hm-muted">
              Si «{{ audio().device }}» no aparece en el móvil, desactiva la VPN o conecta este
              equipo al punto de acceso del móvil para vincularlo.
            </p>
            <div class="row">
              <button type="button" class="hm-btn accent" (click)="himnos.run('openSpotifyApp')">
                <app-himnos-icon name="external" /> Abrir Spotify
              </button>
              <button type="button" class="hm-btn" (click)="changingKey.set(true)">
                Cambiar clave
              </button>
            </div>
          }
        </div>
      </section>
    }
  `,
  styles: `
    section {
      display: flex;
      gap: 14px;
      margin: 16px 20px 0;
      padding: 14px 16px;
      border: 1px solid rgb(255 92 122 / 35%);
      border-radius: 10px;
      background: linear-gradient(120deg, #2d1a26, var(--hm-raised));
    }
    .lead {
      --icon: 24px;
      color: var(--hm-pink);
    }
    .content {
      display: grid;
      flex: 1;
      gap: 6px;
      align-content: center;
      min-width: 0;
    }
    h2 {
      font-size: 14px;
    }
    .error {
      color: #ff9aac;
    }
    form,
    .row {
      display: flex;
      flex-wrap: wrap;
      gap: 8px;
      margin-top: 6px;
    }
    input {
      flex: 1 1 200px;
      min-width: 0;
      height: 34px;
      padding: 0 14px;
      border: 1px solid rgb(255 255 255 / 30%);
      border-radius: 999px;
      background: var(--hm-bg);
      color: #fff;
      font: inherit;
    }
    input::placeholder {
      color: var(--hm-muted);
    }
  `,
})
export class HimnosAudioSetupComponent {
  protected readonly himnos = inject(HimnosService);
  protected readonly audio = this.himnos.audio;
  protected readonly changingKey = signal(false);
  protected readonly askKey = computed(() => {
    const { status } = this.audio();
    return (
      status === 'needsKey' ||
      status === 'failed' ||
      (status === 'needsPairing' && this.changingKey())
    );
  });

  protected readonly keyForm = form(this.himnos.audioKeyDraft, (path) => required(path.key), {
    submission: {
      action: async () => {
        const { key } = this.himnos.audioKeyDraft();
        this.himnos.audioKeyDraft.set({ key: '' });
        this.changingKey.set(false);
        await this.himnos.send({ action: 'setAudioKey', key });
      },
    },
  });

  protected retry(): void {
    void this.himnos.run('retryAudio');
  }
}
