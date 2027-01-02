import { expect, test } from "vitest";
import type { Extension, Settings, Snapshot } from "./api";
import { deleteEffect, limitEffect, markOf, overLimit, progressText, turnOffEffect } from "./copies";

const off: Extension = {
  on: null,
  lost: false,
  newer: false,
  folder: null,
  same_drive: false,
  limits: null,
  waiting: 0,
  copied: 0,
  sending: null,
  paused: false,
  problem: null,
};
const on: Extension = { ...off, on: "folder", folder: "D:\\Backup", limits: { storage_gb: 50, highlight_gb: 10 } };

test("the question before deleting never promises a copy it hasn't seen", () => {
  expect(deleteEffect("77 MB", "off")).toBe("It frees 77 MB and can't be brought back.");
  expect(deleteEffect("77 MB", "whole")).toContain("There is a copy in your folder. openclip can't tell whether");
  for (const found of ["unsure", undefined] as const)
    expect(deleteEffect("77 MB", found)).not.toContain("There is a copy");
  expect(deleteEffect("77 MB", "unsure")).toContain("This may be the last one.");
});

test("marks say no more than is known", () => {
  const mark = (state: string, more = {}) =>
    markOf({ state, checked_at: null, problem: null, ...more } as never);
  expect(markOf(undefined)).toBeUndefined();
  expect(mark("copied", { checked_at: "2027-01-01T12:00:00Z" })!.long).toMatch(/^Copied to your folder, checked on .*2027/);
  expect(mark("gone")!.long).toContain("isn't in your folder any more");
  expect(mark("unsure")!.short).toBe("can't tell");
  expect(mark("waiting", { problem: "no room" })!.long).toContain("no room");
});

test("says how the copying goes", () => {
  expect(progressText(on)).toBe("No clips are backed up yet.");
  expect(progressText({ ...on, copied: 1 })).toBe("1 clip is backed up.");
  expect(progressText({ ...on, copied: 2, waiting: 3 })).toBe("2 clips are backed up. 3 wait, and go on while you aren't playing.");
  expect(progressText({ ...on, waiting: 1, paused: true })).toContain("1 waits until you continue.");
});

test("an extension that is on says that the limits delete nothing", () => {
  const snap = (extension: Extension, used = 52e9, highlights = 0) =>
    ({
      extension,
      total_bytes: used,
      highlight_bytes: highlights,
      settings: { storage_limit_gb: 50, highlight_limit_gb: 10 } as Settings,
    }) as Snapshot;
  expect(overLimit(snap(off))).toBeUndefined();
  expect(overLimit(snap(on, 49e9))).toBeUndefined();
  expect(overLimit(snap(on))).toBe("52.0 GB of 50 GB. Nothing is deleted while your folder is on.");
  expect(overLimit(snap(on, 1e9, 11e9))).toContain("11.0 GB of 10 GB for highlights");
  expect(limitEffect(snap(on), "storage_gb", "usual")).toContain("deletes nothing while your folder is on");
  expect(limitEffect(snap(off), "storage_gb", "usual")).toBe("usual");
  const before = snap({ ...off, limits: { storage_gb: 50, highlight_gb: 0 } });
  expect(limitEffect(before, "storage_gb", "usual")).toContain("It was 50 GB before");
  expect(limitEffect(before, "highlight_gb", "usual")).toBe("usual");
  expect(limitEffect(snap({ ...off, lost: true }), "storage_gb", "usual")).toContain("deletes nothing until");
});

test("turning off says what is only there", () => {
  expect(turnOffEffect(0)).not.toContain("only");
  expect(turnOffEffect(1)).toContain("1 clip is only in your folder");
  expect(turnOffEffect(undefined)).toContain("couldn't look");
  for (const n of [0, 1, undefined]) expect(turnOffEffect(n)).toContain("stays off until you choose it again");
});
