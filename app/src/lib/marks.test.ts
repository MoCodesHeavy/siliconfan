import { expect, it } from "vitest";
import { fanEvents } from "./marks";

it("take_and_give", () => {
  expect(fanEvents([1, 2, 3, 4, 5], [0, 0, 1, 1, 0])).toEqual([{ t: 3, kind: "take" }, { t: 5, kind: "give" }]);
  expect(fanEvents([], [])).toEqual([]);
  expect(fanEvents([1, 2], [1, 1])).toEqual([]);
});
