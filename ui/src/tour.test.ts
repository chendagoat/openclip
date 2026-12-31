import { expect, test } from "vitest";
import type { Snapshot } from "./api";
import { steps } from "./tour";

const snap = (over: object) =>
  ({
    settings: { buffer_seconds: 30, clip_hotkey: "F8" },
    status: { session: false },
    windows: true,
    wayland: false,
    ...over,
  }) as Snapshot;

test("each step is one short sentence", () => {
  for (const { says } of [...steps(snap({})), ...steps(snap({ status: { session: true } }))]) {
    expect(says.length).toBeLessThan(70);
    expect(says.match(/\.(\s|$)/g)).toHaveLength(1);
  }
});

test("only points at what this system has", () => {
  expect(steps(snap({})).at(-1)?.at).toBe("capture");
  expect(steps(snap({ windows: false })).at(-1)?.at).toBe("settings");
  expect(steps(snap({}))[1].says).toContain("F8");
  expect(steps(snap({ wayland: true }))[1].says).toBe("Press this to keep them as a clip.");
});
