import type { Config } from "./ipc";

export type Sheet = null | "fans" | "sensors" | "settings" | "identify";

/** UI-only state (not from the daemon). */
class Ui {
  windowS = $state(300);
  sheet = $state<Sheet>(null);
  config = $state<Config | null>(null);
  canWrite = $state(false);
  recording = $state<{ path: string; since: number } | null>(null);
  toasts = $state<{ id: number; text: string; error?: boolean }[]>([]);
  hidden = $state(false);
  /** Extra chart series added from the Sensors sheet (metric ids). */
  pins = $state<string[]>(JSON.parse(localStorage.getItem("sf.pins") ?? "[]"));

  togglePin(id: string) {
    this.pins = this.pins.includes(id) ? this.pins.filter((p) => p !== id) : [...this.pins, id];
    localStorage.setItem("sf.pins", JSON.stringify(this.pins));
  }
  private nextId = 1;

  toast(text: string, error = false) {
    const id = this.nextId++;
    this.toasts = [...this.toasts, { id, text, error }];
    setTimeout(() => (this.toasts = this.toasts.filter((t) => t.id !== id)), error ? 8000 : 4000);
  }
}

export const ui = new Ui();
