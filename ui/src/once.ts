/** Runs something slow one at a time. What is asked for meanwhile runs once more afterwards, since
 * the one under way may have missed it. */
export function oneAtATime(run: () => Promise<unknown>) {
  let running = false;
  let again = false;
  let stopped = false;
  let timer: ReturnType<typeof setTimeout> | undefined;
  let due = Infinity;

  async function now() {
    clearTimeout(timer);
    due = Infinity;
    if (stopped) return;
    if (running) return void (again = true);
    running = true;
    try {
      await run();
    } finally {
      running = false;
      if (again) {
        again = false;
        now();
      }
    }
  }
  return {
    now,
    /** Within `ms`, together with everything else that is asked for until then. */
    soon(ms: number) {
      if (stopped || Date.now() + ms >= due) return;
      clearTimeout(timer);
      due = Date.now() + ms;
      timer = setTimeout(now, ms);
    },
    stop() {
      stopped = true;
      clearTimeout(timer);
    },
  };
}
