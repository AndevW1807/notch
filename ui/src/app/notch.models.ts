export type NotchState = "idle" | "preview" | "expanded";

export type NotchCommand =
  | { type: "setNotchState"; state: NotchState }
  | { type: "hideTemporarily" }
  | { type: "show" }
  | { type: "quit" };

export type NotchEvent =
  | { type: "notchStateChanged"; state: NotchState }
  | { type: "visibilityChanged"; visible: boolean }
  | { type: "clockUpdated"; time: string };
