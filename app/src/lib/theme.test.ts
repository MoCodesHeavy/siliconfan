import { beforeEach, describe, expect, it } from "vitest";
import { applyGlass, applySeeThrough, glassOpacity, glassSetting } from "./theme";

const root = () => document.documentElement.classList;

beforeEach(() => {
  localStorage.clear();
  document.documentElement.className = "";
});

describe("glass setting", () => {
  it("defaults to clear", () => {
    expect(glassSetting()).toBe("clear");
    applyGlass();
    expect(root().contains("tinted")).toBe(false);
  });

  it("tinted adds the tinted class", () => {
    localStorage.setItem("sf.glass", "tinted");
    applyGlass();
    expect(root().contains("tinted")).toBe(true);
  });

  it("old values map over: reduced → tinted, auto → clear", () => {
    localStorage.setItem("sf.glass", "reduced");
    expect(glassSetting()).toBe("tinted");
    localStorage.setItem("sf.glass", "auto");
    expect(glassSetting()).toBe("clear");
  });
});

describe("see-through window", () => {
  it("only when KWin blurs behind the window", () => {
    applySeeThrough("kde-blur");
    expect(root().contains("see-through")).toBe(true);
    applySeeThrough("none");
    expect(root().contains("see-through")).toBe(false);
  });

  it("also with macOS Liquid Glass", () => {
    applySeeThrough("macos-glass");
    expect(root().contains("see-through")).toBe(true);
    applySeeThrough("none");
  });
});

describe("glass opacity", () => {
  const alpha = () => document.documentElement.style.getPropertyValue("--backdrop-alpha");

  it("defaults to 0 % (the window as before: desktop shows between the cards)", () => {
    expect(glassOpacity()).toBe(0);
    applyGlass();
    expect(alpha()).toBe("0");
  });

  it("sets the backdrop alpha from the stored percent", () => {
    localStorage.setItem("sf.glassOpacity", "65");
    applyGlass();
    expect(alpha()).toBe("0.65");
  });

  it("clamps and ignores junk", () => {
    localStorage.setItem("sf.glassOpacity", "250");
    expect(glassOpacity()).toBe(100);
    localStorage.setItem("sf.glassOpacity", "-5");
    expect(glassOpacity()).toBe(0);
    localStorage.setItem("sf.glassOpacity", "abc");
    expect(glassOpacity()).toBe(0);
  });
});
