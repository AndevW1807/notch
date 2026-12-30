import { Component, input } from "@angular/core";

@Component({
  selector: "app-reloj",
  template: `<span class="time">{{ time() }}</span>`,
  styles: `
    .time {
      display: block;
      font:
        600 13px/1 "Segoe UI",
        sans-serif;
      letter-spacing: 0.04em;
      text-align: center;
      white-space: nowrap;
      font-variant-numeric: tabular-nums;
    }
  `,
})
export class RelojComponent {
  readonly time = input.required<string>();
}
