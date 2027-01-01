import { Component, computed, inject, linkedSignal } from '@angular/core';

import { HimnosCoverComponent } from './himnos-cover.component';
import { HimnosIconComponent, type HimnosIcon } from './himnos-icon.component';
import { HimnosLogoComponent } from './himnos-logo.component';
import { HimnosService } from './himnos.service';

const LINKS: {
  page: 'home' | 'search' | 'library' | 'hymnals' | 'liked';
  label: string;
  icon: HimnosIcon;
}[] = [
  { page: 'home', label: 'Inicio', icon: 'home' },
  { page: 'search', label: 'Buscar', icon: 'search' },
  { page: 'library', label: 'Tu biblioteca', icon: 'library' },
  { page: 'hymnals', label: 'Himnarios', icon: 'book' },
  { page: 'liked', label: 'Me gusta', icon: 'heart' },
];

@Component({
  selector: 'app-himnos-sidebar',
  imports: [HimnosCoverComponent, HimnosIconComponent, HimnosLogoComponent],
  template: `
    <div class="brand">
      <app-himnos-logo alt="" [markOnly]="true" />
      <span>HIMNOS</span>
    </div>
    <nav aria-label="Himnos">
      <ul [class.marked]="activeIndex() >= 0" [style.--at]="marker()">
        @for (link of links; track link.page) {
          @let active = himnos.view().page === link.page;
          <li>
            <button
              type="button"
              class="link"
              [class.active]="active"
              [attr.aria-current]="active ? 'page' : null"
              (click)="himnos.go({ page: link.page })"
            >
              <app-himnos-icon [name]="link.icon" />
              {{ link.label }}
            </button>
          </li>
        }
      </ul>
    </nav>
    <div class="lists hm-scroll">
      @switch (library().load) {
        @case ('failed') {
          <p class="hint">No se pudieron cargar tus playlists.</p>
          <button type="button" class="hm-link hint" (click)="himnos.run('reload')">
            Reintentar
          </button>
        }
        @case ('ready') {
          @if (!library().playlists.length) {
            <p class="hint">Tus playlists aparecerán aquí.</p>
          }
        }
        @default {
          @if (!library().playlists.length) {
            <p class="hint">Cargando playlists…</p>
          }
        }
      }
      <ul aria-label="Tus playlists">
        @for (item of library().playlists; track item.uri) {
          @let active = item.uri === openUri();
          <li>
            <button
              type="button"
              class="list"
              [class.active]="active"
              [class.current]="himnos.isCurrent(item)"
              [attr.aria-current]="active ? 'page' : null"
              (click)="himnos.go({ page: 'collection', uri: item.uri })"
            >
              <app-himnos-cover [cover]="item.cover" />
              <span class="text">
                <span class="title hm-clip">{{ item.title }}</span>
                <span class="sub hm-clip">{{ item.subtitle }}</span>
              </span>
            </button>
          </li>
        }
      </ul>
    </div>
  `,
  styles: `
    :host {
      display: flex;
      flex-direction: column;
      min-height: 0;
      background: var(--hm-surface);
    }
    .brand {
      display: flex;
      flex: none;
      align-items: center;
      gap: 8px;
      height: 56px;
      padding: 0 16px;
      font-size: 18px;
      font-weight: 700;
      letter-spacing: 0.06em;
    }
    app-himnos-logo {
      width: 34px;
    }
    nav {
      margin: 0 10px;
      padding-bottom: 10px;
      border-bottom: 1px solid var(--hm-line);
    }
    nav ul {
      position: relative;
      isolation: isolate;
    }
    /* Marca que se desliza hasta la sección activa. */
    nav ul::before {
      content: '';
      position: absolute;
      inset: 0 0 auto;
      z-index: -1;
      height: 38px;
      border-radius: 8px;
      background: var(--hm-hover);
      box-shadow: inset 3px 0 var(--hm-pink);
      opacity: 0;
      translate: 0 calc(var(--at, 0) * 38px);
      transition:
        translate var(--t-enter) var(--spring),
        opacity var(--t-hover) ease;
    }
    nav ul.marked::before {
      opacity: 1;
    }
    .link,
    .list {
      --press: 0.97;
      display: flex;
      align-items: center;
      gap: 12px;
      width: 100%;
      border-radius: 8px;
      text-align: left;
    }
    .link {
      height: 38px;
      padding: 0 12px;
      color: #c9ccd8;
      font-weight: 600;
    }
    .link:hover,
    .list:hover {
      background: rgb(255 255 255 / 6%);
      color: #fff;
    }
    .active {
      color: #fff;
    }
    .list.active {
      background: var(--hm-hover);
    }
    .link.active {
      background: none;
    }
    .link app-himnos-icon {
      transition:
        color var(--t-hover) ease,
        scale var(--t-enter) var(--spring-bouncy);
    }
    .link:hover app-himnos-icon {
      scale: 1.12;
    }
    .link.active app-himnos-icon,
    .current .title {
      color: var(--hm-pink);
    }
    .lists {
      flex: 1;
      min-height: 0;
      padding: 10px;
    }
    .list {
      gap: 10px;
      padding: 6px;
    }
    .list app-himnos-cover {
      width: 38px;
    }
    .text {
      min-width: 0;
    }
    .title {
      font-weight: 600;
    }
    .sub,
    .hint {
      color: var(--hm-muted);
      font-size: 12px;
    }
    .hint {
      display: block;
      padding: 6px;
    }
  `,
})
export class HimnosSidebarComponent {
  protected readonly himnos = inject(HimnosService);
  protected readonly library = this.himnos.library;
  protected readonly links = LINKS;
  protected readonly activeIndex = computed(() =>
    LINKS.findIndex((link) => link.page === this.himnos.view().page),
  );
  /** La marca se desvanece donde estaba al abrir una colección. */
  protected readonly marker = linkedSignal<number, number>({
    source: this.activeIndex,
    computation: (index, previous) => (index >= 0 ? index : (previous?.value ?? 0)),
  });
  protected readonly openUri = computed(() => {
    const view = this.himnos.view();
    return view.page === 'collection' ? view.uri : null;
  });
}
