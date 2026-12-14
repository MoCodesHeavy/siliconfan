import { describe, expect, it } from "vitest";
import { fmtNum } from "./format";

describe("fmtNum", () => {
  it("rpm uses a thin-space thousands separator", () => expect(fmtNum(1210, "rpm")).toBe("1 210 rpm"));
  it("mhz above 1000 shows as GHz", () => expect(fmtNum(3204, "mhz")).toBe("3.20 GHz"));
  it("mhz below 1000 stays MHz", () => expect(fmtNum(612, "mhz")).toBe("612 MHz"));
  it("watts with one decimal", () => expect(fmtNum(6.234, "watt")).toBe("6.2 W"));
  it("celsius with one decimal", () => expect(fmtNum(41.56, "celsius")).toBe("41.6 °C"));
  it("bytes as GB", () => expect(fmtNum(5.4e9, "bytes")).toBe("5.4 GB"));
  it("missing is a dash", () => expect(fmtNum(undefined, "watt")).toBe("—"));
});
