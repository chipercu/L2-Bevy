import test from "node:test";
import assert from "node:assert/strict";
import { layout } from "../web/layout.mjs";

test("stored layout survives bad data and preserves scene space", () => {
  for (const width of [320, 520, 800, 1280, 1920]) {
    for (const height of [300, 480, 720, 1080]) {
      for (const sizes of [null, {left:-4, right:"x"}, {left:1e9, right:1e9, bottom:1e9}]) {
        const {left, right, bottom} = layout(sizes, width, height);
        assert.ok(width - left - right - 12 >= 240);
        assert.ok(height - bottom - 50 >= 160);
      }
    }
  }
});
test("collapsed panels stay collapsed", () => {
  const hidden = {left:0, right:0, bottom:0};
  assert.deepEqual(layout(hidden, 1280, 720), hidden);
});
