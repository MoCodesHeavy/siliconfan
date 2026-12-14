import { beforeEach, expect, it } from "vitest";
import { render } from "@testing-library/svelte";
import FanStrip from "./FanStrip.svelte";
import { store } from "../lib/store.svelte";
import { ui } from "../lib/ui.svelte";
import type { FanStatus } from "../lib/ipc";

const fan: FanStatus = {
  index: 0, mode: { mode: "apple" }, decision: { rpm: 1200, apple: 1200, per_curve: [] },
  apple_target: 1200, min: 1199, max: 7199, ramp_hold_s: null,
};

beforeEach(() => {
  store.service = { up: true };
  store.status = { state: "auto" };
  ui.canWrite = true;
  ui.config = null;
});

it("fan_strip_no_fan", () => {
  store.status = { state: "monitor_only", reason: "No fan on this Mac" };
  const { getByText } = render(FanStrip, { props: { fans: [], windowS: 300 } });
  expect(getByText("No fan on this Mac")).toBeTruthy();
});

it("service_down_is_not_reported_as_no_fan", () => {
  store.service = { up: false, reason: "connection refused" };
  const { getByText, queryByText } = render(FanStrip, { props: { fans: [], windowS: 300 } });
  expect(getByText("siliconfand isn't running")).toBeTruthy();
  expect(queryByText("No fan on this Mac")).toBeNull();
});

it("waiting_for_first_data_is_not_no_fan", () => {
  const { queryByText } = render(FanStrip, { props: { fans: [], windowS: 300 } });
  expect(queryByText("No fan on this Mac")).toBeNull();
});

it("controls_disabled_while_service_down", () => {
  store.service = { up: false };
  const { getByRole } = render(FanStrip, { props: { fans: [fan], windowS: 300 } });
  expect((getByRole("button", { name: "Custom" }) as HTMLButtonElement).disabled).toBe(true);
});
