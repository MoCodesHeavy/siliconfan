import { describe, expect, it } from "vitest";
import { aneHeadline, anePower } from "./ane";
import { fmtNum, fmtRpm } from "./format";

describe("aneHeadline", () => {
  it("shows load", () => expect(aneHeadline(37.4)).toEqual({ value: "37 %" }));
  it("0 % is a value", () => expect(aneHeadline(0)).toEqual({ value: "0 %" }));
  it("no load means the driver isn't loaded, never 0 %", () => expect(aneHeadline(undefined)).toEqual({ tag: "driver not loaded" }));
  it("macOS: active or idle from memory traffic", () => {
    expect(aneHeadline(undefined, 9.3e9)).toEqual({ value: "active" });
    expect(aneHeadline(undefined, 0.04e9)).toEqual({ value: "idle" });
    expect(aneHeadline(undefined, 0)).toEqual({ value: "idle" });
  });
  it("load wins over traffic", () => expect(aneHeadline(12, 9e9)).toEqual({ value: "12 %" }));
});

describe("anePower", () => {
  it("own reading", () => expect(anePower(1.72, "CPU power")).toBe("1.7 W"));
  it("shared rail says where the watts are", () => expect(anePower(undefined, "CPU + Neural Engine power")).toBe("power in CPU + ANE"));
  it("nothing known", () => expect(anePower(undefined, "CPU power")).toBe(""));
});

describe("bytes per second", () => {
  it("GB/s from 1 GB/s up, MB/s below", () => {
    expect(fmtNum(9.3e9, "bytes_per_second")).toBe("9.3 GB/s");
    expect(fmtNum(42e6, "bytes_per_second")).toBe("42 MB/s");
  });
});

describe("count unit", () => {
  it("groups thousands with no unit text", () => expect(fmtNum(1234, "count")).toBe(fmtRpm(1234)));
});
