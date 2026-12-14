import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { fireEvent, render } from "@testing-library/svelte";

const stops = { cpu: vi.fn(), gpu: vi.fn(), mem: vi.fn() };
vi.mock("../lib/load", () => ({
  startCpu: () => stops.cpu,
  startMem: () => stops.mem,
  startGpu: () => stops.gpu,
}));
const setConfig = vi.fn(async () => {});
vi.mock("../lib/ipc", async (orig) => ({ ...(await orig<object>()), source: () => ({ setConfig }) }));

import IdentifySheet from "./IdentifySheet.svelte";
import { ui } from "../lib/ui.svelte";

beforeEach(() => {
  vi.useFakeTimers();
  ui.canWrite = true;
  ui.config = {
    mode: "auto", poll_ms: 1000, down_delay_s: 10, history_len: 3600, curves: [],
    rewrite_threshold_rpm: 50, sensor_names: {},
  };
});
afterEach(() => vi.useRealTimers());

it("cancel_saves_nothing", async () => {
  const { getByRole } = render(IdentifySheet);
  await fireEvent.click(getByRole("button", { name: "Start" }));
  await vi.advanceTimersByTimeAsync(21_000); // into the CPU phase
  await fireEvent.click(getByRole("button", { name: "Cancel" }));
  expect(stops.cpu).toHaveBeenCalled();
  expect(setConfig).not.toHaveBeenCalled();
});
