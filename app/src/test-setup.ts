// jsdom lacks these browser APIs that uPlot and the charts touch at import/mount time.
if (!window.matchMedia) {
  window.matchMedia = ((q: string) => ({
    matches: false, media: q, onchange: null,
    addListener() {}, removeListener() {}, addEventListener() {}, removeEventListener() {}, dispatchEvent: () => false,
  })) as unknown as typeof window.matchMedia;
}
if (!("ResizeObserver" in window)) {
  (window as any).ResizeObserver = class { observe() {} unobserve() {} disconnect() {} };
}

import { afterEach } from "vitest";
import { cleanup } from "@testing-library/svelte";
afterEach(() => cleanup());
