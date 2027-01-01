import { Component, computed, inject, signal } from '@angular/core';

import { HimnosCoverComponent } from './himnos-cover.component';
import { HimnosIconComponent } from './himnos-icon.component';
import { HimnosTimePipe } from './himnos-time.pipe';
import { HimnosService } from './himnos.service';

const REPEAT_LABELS = {
  off: 'Repetir: desactivado',
  all: 'Repetir: toda la lista',
  one: 'Repetir: una canción',
};

@Component({
  selector: 'app-himnos-player-bar',
  imports: [HimnosCoverComponent, HimnosIconComponent, HimnosTimePipe],
  host: { role: 'region', 'aria-label': 'Reproductor' },
  templateUrl: './himnos-player-bar.component.html',
  styleUrl: './himnos-player-bar.component.css',
})
export class HimnosPlayerBarComponent {
  protected readonly himnos = inject(HimnosService);
  protected readonly player = this.himnos.player;
  protected readonly nav = this.himnos.nav;

  /** Posición mientras se arrastra la barra. */
  protected readonly scrub = signal<number | null>(null);
  protected readonly duration = computed(() => this.player().track?.durationMs ?? 0);
  protected readonly position = computed(() => this.scrub() ?? this.himnos.position());
  protected readonly progress = computed(() =>
    this.duration() ? (this.position() / this.duration()) * 100 : 0,
  );
  protected readonly volume = computed(() => (this.player().muted ? 0 : this.player().volume));
  protected readonly liked = computed(() => {
    const uri = this.himnos.playingUri();
    return !!uri && !!this.himnos.liked()[uri];
  });
  protected readonly repeatLabel = computed(() => REPEAT_LABELS[this.player().repeat]);

  protected value(event: Event): number {
    return Number((event.target as HTMLInputElement).value);
  }

  protected seek(event: Event): void {
    const positionMs = this.value(event);
    this.himnos.position.set(positionMs);
    this.scrub.set(null);
    void this.himnos.send({ action: 'seek', positionMs });
  }

  protected setVolume(event: Event): void {
    void this.himnos.send({ action: 'setVolume', volume: this.value(event) });
  }
}
