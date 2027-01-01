import { Service, computed, inject, signal } from '@angular/core';

import { NotchBridge } from '../notch-bridge.service';
import type { ModuleId, ModuleInfo } from '../notch.models';

/** Lista de apps del notch tal como la publica Rust. */
@Service()
export class AppsService {
  private readonly bridge = inject(NotchBridge);
  private readonly current = signal<ModuleInfo[] | null>(null);
  private readonly changing = signal<ModuleId[]>([]);

  readonly loaded = computed(() => this.current() !== null);
  readonly all = computed(() => this.current() ?? []);
  readonly enabled = computed(() => this.all().filter((app) => app.enabled));

  apply(modules: ModuleInfo[]): void {
    this.current.set(modules);
    this.changing.set([]);
  }

  isEnabled(id: ModuleId): boolean {
    return this.enabled().some((app) => app.id === id);
  }

  isChanging(id: ModuleId): boolean {
    return this.changing().includes(id);
  }

  async toggle(app: ModuleInfo): Promise<void> {
    if (this.isChanging(app.id)) {
      return;
    }
    this.changing.update((ids) => [...ids, app.id]);
    try {
      await this.bridge.send({
        type: 'setModuleEnabled',
        module: app.id,
        enabled: !app.enabled,
      });
    } catch (error) {
      this.changing.update((ids) => ids.filter((id) => id !== app.id));
      throw error;
    }
  }
}
