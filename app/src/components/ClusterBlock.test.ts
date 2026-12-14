import { expect, it } from "vitest";
import { render } from "@testing-library/svelte";
import ClusterBlock from "./ClusterBlock.svelte";

const base = { name: "Avalanche", core_type: "performance" as const, cpus: [4, 5, 6, 7], max_mhz: 3204 };

it("performance governor says clocks are pinned", () => {
  const { getByText } = render(ClusterBlock, { props: { cluster: { ...base, governor: "performance" }, index: 0 } });
  expect(getByText(/pinned at max/)).toBeTruthy();
});

it("other governors are just named", () => {
  const { getByText, queryByText } = render(ClusterBlock, { props: { cluster: { ...base, governor: "schedutil" }, index: 0 } });
  expect(getByText(/governor schedutil/)).toBeTruthy();
  expect(queryByText(/pinned at max/)).toBeNull();
});
