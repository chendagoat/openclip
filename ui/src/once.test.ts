import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { oneAtATime } from "./once";

beforeEach(() => void vi.useFakeTimers());
afterEach(() => void vi.useRealTimers());

/** Something slow that counts how often it ran, and how often at once. */
function slow(ms: number) {
  const seen = { runs: 0, now: 0, most: 0 };
  const run = async () => {
    seen.runs++;
    seen.most = Math.max(seen.most, ++seen.now);
    await new Promise((done) => setTimeout(done, ms));
    seen.now--;
  };
  return { seen, run };
}

test("many changes are looked at together, and never two at once", async () => {
  const { seen, run } = slow(500);
  const look = oneAtATime(run);
  look.now();
  for (let i = 0; i < 50; i++) {
    look.soon(10_000);
    await vi.advanceTimersByTimeAsync(400); // a clip is done every 0.4 s
  }
  await vi.advanceTimersByTimeAsync(20_000);
  expect(seen.runs).toBeLessThanOrEqual(4);
  expect(seen.runs).toBeGreaterThanOrEqual(3); // it doesn't wait for the last one either
  expect(seen.most).toBe(1);
});

test("a change during a look is looked at afterwards", async () => {
  const { seen, run } = slow(500);
  const look = oneAtATime(run);
  look.now();
  look.now();
  look.now();
  await vi.advanceTimersByTimeAsync(2000);
  expect(seen.runs).toBe(2);
});

test("the sooner of two waits counts, and nothing runs once it has stopped", async () => {
  const { seen, run } = slow(0);
  const look = oneAtATime(run);
  look.soon(10_000);
  look.soon(300);
  await vi.advanceTimersByTimeAsync(400);
  expect(seen.runs).toBe(1);
  look.soon(300);
  look.stop();
  await vi.advanceTimersByTimeAsync(20_000);
  expect(seen.runs).toBe(1);
});
