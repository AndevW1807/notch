import { Component, ElementRef, effect, inject, output, signal, viewChild } from '@angular/core';
import { FormField, FormRoot, form } from '@angular/forms/signals';

import { HimnosCoverComponent } from './himnos-cover.component';
import { HimnosIconComponent } from './himnos-icon.component';
import { HimnosService } from './himnos.service';

@Component({
  selector: 'app-himnos-topbar',
  imports: [FormField, FormRoot, HimnosCoverComponent, HimnosIconComponent],
  host: { '(keydown.escape)': 'closeMenu($event)' },
  template: `
    <div class="group">
      <button
        type="button"
        class="hm-icon-btn"
        aria-label="Atrás"
        title="Atrás"
        [disabled]="!nav().canBack"
        (click)="himnos.run('back')"
      >
        <app-himnos-icon name="back" />
      </button>
      <button
        type="button"
        class="hm-icon-btn"
        aria-label="Adelante"
        title="Adelante"
        [disabled]="!nav().canForward"
        (click)="himnos.run('forward')"
      >
        <app-himnos-icon name="forward" />
      </button>
    </div>

    <div class="group center">
      <button
        type="button"
        class="hm-icon-btn home"
        aria-label="Ir al inicio"
        title="Inicio"
        (click)="himnos.go({ page: 'home' })"
      >
        <app-himnos-icon name="home" />
      </button>
      <form role="search" [formRoot]="searchForm">
        <app-himnos-icon name="search" />
        <input
          #search
          type="search"
          autocomplete="off"
          spellcheck="false"
          aria-label="Buscar en Spotify"
          placeholder="¿Qué quieres escuchar? Himnos, coros, alabanzas…"
          [formField]="searchForm.query"
        />
      </form>
    </div>

    <div class="group end">
      <div class="profile">
        <button
          #avatar
          type="button"
          class="avatar"
          aria-label="Perfil"
          aria-controls="himnos-profile"
          [attr.aria-expanded]="menuOpen()"
          (click)="menuOpen.set(!menuOpen())"
        >
          <app-himnos-cover [cover]="profile()?.avatar" fallback="user" />
        </button>
        @if (menuOpen()) {
          <div
            id="himnos-profile"
            class="menu"
            animate.enter="motion-pop-in"
            animate.leave="motion-pop-out"
          >
            <p class="name hm-clip">{{ profile()?.name ?? 'Cuenta de Spotify' }}</p>
            <button type="button" (click)="himnos.run('logout')">
              <app-himnos-icon name="logout" /> Cerrar sesión
            </button>
          </div>
        }
      </div>
      <button
        type="button"
        class="hm-icon-btn"
        aria-label="Volver a los módulos"
        title="Volver a los módulos"
        (click)="closed.emit()"
      >
        <app-himnos-icon name="grid" />
      </button>
      <button
        type="button"
        class="hm-icon-btn"
        aria-label="Contraer el notch"
        title="Contraer"
        (click)="collapsed.emit()"
      >
        <app-himnos-icon name="up" />
      </button>
    </div>
  `,
  styleUrl: './himnos-topbar.component.css',
})
export class HimnosTopbarComponent {
  protected readonly himnos = inject(HimnosService);
  protected readonly nav = this.himnos.nav;
  protected readonly profile = () => this.himnos.library().profile;
  protected readonly menuOpen = signal(false);

  readonly closed = output();
  readonly collapsed = output();

  private readonly search = viewChild.required<ElementRef<HTMLInputElement>>('search');
  private readonly avatar = viewChild.required<ElementRef<HTMLButtonElement>>('avatar');

  protected readonly searchForm = form(this.himnos.searchDraft, {
    submission: { action: async () => this.submit() },
  });

  constructor() {
    effect(() => {
      const { query } = this.himnos.searchDraft();
      void this.himnos.send({ action: 'search', query });
    });
    effect(() => {
      if (this.himnos.view().page === 'search') {
        this.search().nativeElement.focus({ preventScroll: true });
      }
    });
  }

  focusSearch(): void {
    this.search().nativeElement.focus();
    this.search().nativeElement.select();
  }

  protected closeMenu(event: Event): void {
    if (this.menuOpen()) {
      event.stopPropagation();
      this.menuOpen.set(false);
      this.avatar().nativeElement.focus();
    }
  }

  private submit(): void {
    this.himnos.go({ page: 'search' });
  }
}
