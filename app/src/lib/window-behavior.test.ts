import { beforeEach, describe, expect, it } from "vitest";
import { closeSetting, minimizeSetting, onClose, onMinimize } from "./window-behavior";

describe("window behaviour", () => {
  beforeEach(() => localStorage.clear());

  it("close_hides_by_default", () => {
    expect(onClose("tray", false)).toBe("hide");
    expect(closeSetting()).toBe("tray");
  });
  it("close_hides_even_while_recording", () => {
    expect(onClose("tray", true)).toBe("hide");
  });
  it("close_quit_confirms_when_recording", () => {
    expect(onClose("quit", true)).toBe("confirm-quit");
    expect(onClose("quit", false)).toBe("quit");
  });
  it("minimize_setting", () => {
    expect(onMinimize("mini")).toBe("mini");
    expect(minimizeSetting()).toBe("taskbar");
  });
});
