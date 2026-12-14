/** What closing and minimizing the main window do (Settings → When closed / Minimize to). */
export type CloseSetting = "tray" | "quit";
export type MinimizeSetting = "taskbar" | "mini";

export function closeSetting(): CloseSetting {
  return localStorage.getItem("sf.close") === "quit" ? "quit" : "tray";
}

export function minimizeSetting(): MinimizeSetting {
  return localStorage.getItem("sf.minimize") === "mini" ? "mini" : "taskbar";
}

/** Keeping it in the tray never stops a recording (the app keeps running); only quitting asks. */
export function onClose(setting: CloseSetting, recording: boolean): "hide" | "confirm-quit" | "quit" {
  if (setting === "tray") return "hide";
  return recording ? "confirm-quit" : "quit";
}

export function onMinimize(setting: MinimizeSetting): "taskbar" | "mini" {
  return setting;
}
