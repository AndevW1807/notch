import { Pipe, type PipeTransform } from '@angular/core';

@Pipe({ name: 'himnosTime' })
export class HimnosTimePipe implements PipeTransform {
  transform(ms: number): string {
    const total = Math.max(0, Math.floor(ms / 1000));
    return `${Math.floor(total / 60)}:${String(total % 60).padStart(2, '0')}`;
  }
}
