import { describe, expect, it } from "vitest";
import cap from "../../src-tauri/capabilities/default.json";

describe("window capabilities", () => {
  it("lets the close handler destroy the window (else the close button does nothing)", () => {
    expect(cap.permissions).toContain("core:window:allow-destroy");
  });
  it("covers the mini window and the hide/show/drag/position calls", () => {
    expect(cap.windows).toContain("mini");
    for (const p of [
      "core:window:allow-hide", "core:window:allow-show", "core:window:allow-unminimize",
      "core:window:allow-is-minimized", "core:window:allow-set-focus",
      "core:window:allow-start-dragging", "core:window:allow-set-position",
      "core:window:allow-outer-position", "core:window:allow-available-monitors",
    ]) expect(cap.permissions).toContain(p);
  });
});
