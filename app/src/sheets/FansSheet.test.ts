import { beforeEach, expect, it } from "vitest";
import { render } from "@testing-library/svelte";
import FansSheet from "./FansSheet.svelte";
import { ui } from "../lib/ui.svelte";
import { store } from "../lib/store.svelte";

beforeEach(() => {
  store.info = new Map([["hwmon.macsmc_hwmon.heatpipe-power", { id: "hwmon.macsmc_hwmon.heatpipe-power", label: "Heatpipe Power", group: "power", unit: "watt", role: "power.heatpipe" }]]);
  ui.config = {
    mode: "custom", poll_ms: 1000, down_delay_s: 10, history_len: 3600,
    rewrite_threshold_rpm: 50,
    curves: [
      { name: "heatpipe", input: "hwmon.macsmc_hwmon.heatpipe-power", points: [[8, 1200], [25, 6000]], enabled: true },
      { name: "typo", input: "x.y", points: [[1, 2000]], enabled: true },
    ],
  };
});

it("missing_input_badge", () => {
  ui.canWrite = true;
  const { getAllByText } = render(FansSheet);
  expect(getAllByText("sensor missing").length).toBe(1);
});

it("controls_disabled_without_write", () => {
  ui.canWrite = false;
  const { getByRole } = render(FansSheet);
  const apply = getByRole("button", { name: "Apply" }) as HTMLButtonElement;
  expect(apply.disabled).toBe(true);
  expect(apply.title).toBe("Needs an administrator account");
});

it("auto_mode_shows_apples_curve_and_locks_yours", () => {
  ui.canWrite = true;
  ui.config = { ...ui.config!, mode: "auto" };
  const { getByText, getByRole } = render(FansSheet);
  expect(getByText(/Apple is in control/)).toBeTruthy();
  expect((getByRole("textbox", { name: /Name/ }) as HTMLInputElement).disabled).toBe(true);
  expect((getByRole("button", { name: "+ add curve" }) as HTMLButtonElement).disabled).toBe(true);
});

it("custom_mode_curves_editable", () => {
  ui.canWrite = true;
  const { queryByText, getByRole } = render(FansSheet);
  expect(queryByText(/Apple is in control/)).toBeNull();
  expect((getByRole("textbox", { name: /Name/ }) as HTMLInputElement).disabled).toBe(false);
});
