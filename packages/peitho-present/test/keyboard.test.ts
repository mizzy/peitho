import { expect, it } from "vitest";
import { keyMap } from "../src/keyboard";

it("exports_canonical_navigation_key_map", () => {
  expect(Array.from(keyMap)).toEqual([
    ["ArrowRight", "next"],
    ["PageDown", "next"],
    ["ArrowLeft", "prev"],
    ["PageUp", "prev"],
    ["Home", "first"],
    ["End", "last"],
    [" ", "next"]
  ]);
  expect(keyMap.has("p")).toBe(false);
  expect(keyMap.has("Enter")).toBe(false);
});
