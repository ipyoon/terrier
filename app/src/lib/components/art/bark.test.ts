import assert from "node:assert/strict";
import { test } from "node:test";
import { advance, atRest, glyphs, loaded, MOUTH, placement, settled, type Body } from "./bark.ts";

const FRAME = 1 / 60;

function run(
  bodies: Body[],
  seconds: number,
  pointer: { x: number; y: number } | null = null,
  step = FRAME,
) {
  let current = bodies;

  for (let time = 0; time < seconds; time += step) {
    current = current.map((body, index) => advance(body, glyphs[index], pointer, step));
  }

  return current;
}

void test("barked symbols leave the mouth and settle where they belong", () => {
  const start = loaded();
  assert.ok(start.every(({ x, y }) => x === MOUTH.x && y === MOUTH.y));

  const end = run(start, 5);
  const after = run(end, FRAME);

  for (const [index, body] of end.entries()) {
    assert.ok(Math.hypot(body.x - glyphs[index].x, body.y - glyphs[index].y) < 0.5);
    assert.ok(settled(body, after[index]));
  }
});

void test("symbols stay near their places on the slowest allowed frame", () => {
  for (const body of run(loaded(), 5, null, 1 / 30)) {
    assert.ok(Math.hypot(body.x - MOUTH.x, body.y - MOUTH.y) < 1000);
  }
});

void test("a symbol moves away from a close pointer and ignores a far one", () => {
  const { x, y } = glyphs[0];
  const [pushed] = run(atRest(), 2, { x: x - 40, y });
  const [ignored] = run(atRest(), 2, { x: x - 400, y });

  assert.ok(pushed.x > x + 5);
  assert.deepEqual(ignored, atRest()[0]);
});

void test("a symbol is hidden in the mouth and full size at rest", () => {
  assert.ok(placement(loaded()[0], glyphs[0]).endsWith("scale(0.000)"));
  assert.ok(placement(atRest()[0], glyphs[0]).endsWith("scale(1.000)"));
});
