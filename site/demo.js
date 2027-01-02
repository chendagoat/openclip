// The home page's only script: a small game with openclip's recorder and trimmer on it, and the
// download that fits this computer. It loads nothing, keeps nothing and sends nothing.

const $ = (id) => document.getElementById(id);
const calm = matchMedia("(prefers-reduced-motion: reduce)");

/* The game. Everything in it follows from the time and from a log of aims and shots, so any
   moment of the last 30 seconds can be drawn again. That is what gets "recorded". */
const W = 960;
const H = 540;
const HELD = 30;
const EVERY = 2.4; // seconds between two clays
const aims = []; // { t, x, y }
const shots = []; // { t, x, y, clay }, clay is -1 for a miss
let now = 0;

/** The same number between 0 and 1 for the same input, every time. */
const chance = (n, salt) => {
  const v = Math.sin(n * 127.1 + salt * 311.7) * 43758.5453;
  return v - Math.floor(v);
};

function clay(n, t) {
  const age = t - n * EVERY;
  if (age < 0 || age > 2.25) return null;
  const way = chance(n, 1) < 0.5 ? 1 : -1;
  return {
    x: (way > 0 ? 70 : 890) + way * (320 + 110 * chance(n, 2)) * age,
    y: 440 - (440 + 90 * chance(n, 3)) * age + 205 * age * age,
    age,
  };
}

const bot = { x: 480, y: 300 };
let player = null; // where the visitor aims
let playedAt = -99;

function shoot(x, y, reach) {
  const n = Math.floor(now / EVERY);
  const c = clay(n, now);
  const gone = shots.some((s) => s.clay === n);
  const hit = c && !gone && Math.hypot(c.x - x, c.y - y) < reach;
  shots.push({ t: now, x, y, clay: hit ? n : -1 });
  return hit;
}

function step(dt) {
  const before = now;
  now += dt;
  if (player && now - playedAt > 6) player = null;
  if (player) {
    Object.assign(bot, player);
  } else {
    const n = Math.floor(now / EVERY);
    const at = (n + 0.42 + 0.14 * chance(n, 4)) * EVERY;
    const c = clay(n, now);
    const good = chance(n, 5) > 0.6;
    const off = good ? 0 : 54;
    const ease = 1 - Math.exp(-dt * (good ? 11 : 7));
    const done = now > at + 0.2;
    bot.x += ((c && !done ? c.x + off : 480) - bot.x) * ease * (done ? 0.15 : 1);
    bot.y += ((c && !done ? c.y + off / 2 : 290) - bot.y) * ease * (done ? 0.15 : 1);
    if (before < at && now >= at) shoot(bot.x, bot.y, 46);
  }
  aims.push({ t: now, x: bot.x, y: bot.y });
  if (aims.length > 9000) aims.splice(0, aims.findIndex((a) => a.t > now - HELD - 1));
  while (shots[0]?.t < now - HELD - 3) shots.shift();
}

/** The last aim at or before `t`. */
function aimAt(t) {
  let low = 0;
  let high = aims.length - 1;
  while (low < high) {
    const mid = (low + high + 1) >> 1;
    if (aims[mid].t <= t) low = mid;
    else high = mid - 1;
  }
  return aims[low];
}

/* Drawing. */
const canvas = $("game");
const paint = canvas.getContext("2d");
const back = document.createElement("canvas");
const front = document.createElement("canvas");

function ridge(to, color, base, rise, seed) {
  to.fillStyle = color;
  to.beginPath();
  to.moveTo(0, H + 2);
  for (let x = 0; x <= W; x += 6) {
    const y =
      Math.sin(x / 190 + seed) * rise + Math.sin(x / 71 + seed * 3) * rise * 0.35 + Math.sin(x / 23 + seed * 7) * rise * 0.08;
    to.lineTo(x, base - y);
  }
  to.lineTo(W, H + 2);
  to.fill();
}

function fit() {
  const scale = Math.min(2, (canvas.clientWidth * (devicePixelRatio || 1)) / W) || 1;
  for (const c of [canvas, back, front]) {
    c.width = Math.round(W * scale);
    c.height = Math.round(H * scale);
    c.getContext("2d").setTransform(scale, 0, 0, scale, 0, 0);
  }
  const b = back.getContext("2d");
  const sky = b.createLinearGradient(0, 0, 0, 430);
  sky.addColorStop(0, "#1d1b20");
  sky.addColorStop(0.45, "#4a3130");
  sky.addColorStop(0.8, "#9a5a37");
  sky.addColorStop(1, "#cf8a45");
  b.fillStyle = sky;
  b.fillRect(0, 0, W, H);
  const glow = b.createRadialGradient(640, 335, 20, 640, 335, 300);
  glow.addColorStop(0, "rgba(255, 214, 140, 0.55)");
  glow.addColorStop(1, "rgba(255, 190, 110, 0)");
  b.fillStyle = glow;
  b.fillRect(0, 0, W, H);
  b.fillStyle = "#fbdca6";
  b.beginPath();
  b.arc(640, 335, 36, 0, 7);
  b.fill();
  ridge(b, "#7d4a33", 372, 34, 1.2);
  ridge(b, "#54352a", 418, 26, 4.1);
  ridge(front.getContext("2d"), "#1f1a18", 480, 20, 2.3);
}

const layer = (c) => paint.drawImage(c, 0, 0, W, H);

function draw(t) {
  layer(back);
  const n = Math.floor(t / EVERY);
  const c = clay(n, t);
  const broken = shots.find((s) => s.clay === n && s.t <= t);
  if (c && !broken) {
    paint.save();
    paint.translate(c.x, c.y);
    paint.rotate(Math.sin(c.age * 5) * 0.25);
    paint.fillStyle = "#2a1c17";
    paint.beginPath();
    paint.ellipse(0, 4, 19, 7, 0, 0, 7);
    paint.fill();
    paint.fillStyle = "#fff0d2";
    paint.beginPath();
    paint.ellipse(0, 0, 19, 7, 0, 0, 7);
    paint.fill();
    paint.restore();
  }
  for (const s of shots) {
    const age = t - s.t;
    if (age < 0 || age > 1.1) continue;
    if (age < 0.14) {
      paint.strokeStyle = `rgba(255, 236, 196, ${1 - age / 0.14})`;
      paint.lineWidth = 3;
      paint.beginPath();
      paint.moveTo(480, H);
      paint.lineTo(s.x, s.y);
      paint.stroke();
    }
    if (s.clay < 0) continue;
    paint.fillStyle = `rgba(255, 228, 170, ${Math.max(0, 0.5 - age * 1.8)})`;
    paint.beginPath();
    paint.arc(s.x, s.y, 20 + age * 130, 0, 7);
    paint.fill();
    for (let i = 0; i < 16; i++) {
      const turn = chance(s.clay + i, 6) * 6.283;
      const speed = 60 + 190 * chance(s.clay + i, 7);
      paint.fillStyle = i % 3 ? `rgba(255, 240, 210, ${1 - age / 1.1})` : `rgba(229, 169, 60, ${1 - age / 1.1})`;
      paint.save();
      paint.translate(s.x + Math.cos(turn) * speed * age, s.y + Math.sin(turn) * speed * age + 240 * age * age);
      paint.rotate(turn + age * 9);
      paint.fillRect(-5, -2.5, 10, 5);
      paint.restore();
    }
  }
  layer(front);
  const a = aimAt(t);
  paint.strokeStyle = "#fff6e4";
  paint.lineWidth = 2.5;
  paint.beginPath();
  paint.arc(a.x, a.y, 15, 0, 7);
  for (const [x, y] of [[1, 0], [-1, 0], [0, 1], [0, -1]]) {
    paint.moveTo(a.x + x * 10, a.y + y * 10);
    paint.lineTo(a.x + x * 24, a.y + y * 24);
  }
  paint.stroke();
}

/* The recorder and the trimmer. */
const demo = $("demo");
const strip = $("strip");
const track = $("track");
const inputs = { at: $("at"), start: $("start"), end: $("end") };
const line = $("line");
const SHORTEST = 0.5;
let clip = null; // { from, at, start, end } while trimming
let playing = !calm.matches;
let seen = true;
let last = 0;
let frame = 0;
let second = -1;
let cheerUntil = 0;
let saving = false;

const time = (s) => `${Math.floor(s / 60)}:${(Math.floor((s % 60) * 10 + 0.001) / 10).toFixed(1).padStart(4, "0")}`;
const megabytes = (s) => Math.max(1, Math.round(s * 2.5)); // 20 megabits, as openclip comes

for (let i = 0; i < HELD; i++) strip.append(document.createElement("i"));

/** One bar for each second that is held, as tall as what happened in it. */
function bars() {
  second = Math.floor(now);
  [...strip.children].forEach((bar, i) => {
    const s = second - HELD + 1 + i;
    const there = shots.filter((x) => Math.floor(x.t) === s);
    const tall = there.some((x) => x.clay >= 0) ? 1 : there.length ? 0.7 : 0.36 + 0.2 * chance(s, 8);
    bar.style.transform = `scaleY(${tall.toFixed(2)})`;
  });
}

function say(text) {
  if (line.textContent !== text) line.textContent = text;
}

function liveLine() {
  if (now < cheerUntil) say("Nice shot. Press F8 before it's gone.");
  else if (!playing) say("Paused. The last 30 seconds are still held.");
  else say("Holding the last 30 seconds. Shoot a clay, or just watch.");
}

function show() {
  if (!clip) {
    if (Math.floor(now) !== second) bars();
    liveLine();
    draw(now);
    return;
  }
  const place = (s) => `${(s / HELD) * 100}%`;
  $("kept").style.left = place(clip.start);
  $("kept").style.right = place(HELD - clip.end);
  $("head").style.left = place(clip.at);
  for (const which of ["start", "end"]) {
    $(`grip-${which}`).style.left = place(clip[which]);
    $(`grip-${which}`).firstElementChild.textContent = time(clip[which]);
  }
  for (const [which, input] of Object.entries(inputs)) {
    input.value = clip[which];
    input.setAttribute("aria-valuetext", time(clip[which]));
  }
  $("clock").textContent = time(clip.at);
  draw(clip.from + clip.at);
}

function tick(stamp) {
  frame = 0;
  const dt = Math.min(0.05, (stamp - last) / 1000);
  last = stamp;
  if (!clip) step(dt);
  else {
    clip.at += dt;
    if (clip.at >= clip.end || clip.at < clip.start) clip.at = clip.start;
  }
  show();
  run();
}

/** Draws on only while there is something to see. */
function run() {
  if (frame || !playing || !seen || document.hidden) return;
  frame = requestAnimationFrame(tick);
}

function play(on) {
  playing = on;
  demo.classList.toggle("playing", on);
  const what = clip ? "clip" : "game";
  $("play").setAttribute("aria-label", on ? `Pause the ${what}` : `Play the ${what}`);
  last = performance.now();
  show();
  run();
}

function save() {
  if (clip || saving) return;
  saving = true;
  demo.classList.add("cut");
  setTimeout(open, calm.matches ? 0 : 380);
}

function open() {
  saving = false;
  const inside = demo.contains(document.activeElement);
  const wasPlaying = playing;
  // Starts shortly before the end, where whatever made you press the key is.
  clip = { from: now - HELD, at: HELD - 6, start: 0, end: HELD, resume: wasPlaying };
  demo.classList.remove("cut");
  demo.classList.add("trimming");
  say("There it is. Drag the amber ends to the part worth keeping.");
  $("said").textContent = "Saved the last 30 seconds. You can trim the clip now.";
  play(!calm.matches);
  if (inside) inputs.start.focus({ preventScroll: true });
}

function close() {
  if (!clip) return;
  const inside = demo.contains(document.activeElement);
  const resume = clip.resume;
  clip = null;
  cheerUntil = 0;
  second = -1;
  demo.classList.remove("trimming");
  $("said").textContent = "";
  play(resume);
  if (inside) $("save").focus({ preventScroll: true });
}

function keep() {
  const long = clip.end - clip.start;
  const text =
    long > HELD - 0.05
      ? "That's all of it. Drag an amber end first."
      : `In openclip that is a new clip now: ${time(long)}, about ${megabytes(long)} MB. The long one stays.`;
  say(text);
  $("said").textContent = text;
}

$("play").addEventListener("click", () => play(!playing));
$("save").addEventListener("click", save);
$("back").addEventListener("click", close);
$("keep").addEventListener("click", keep);
inputs.at.addEventListener("input", () => {
  clip.at = Math.min(clip.end, Math.max(clip.start, +inputs.at.value));
  play(false);
});
inputs.start.addEventListener("input", () => {
  clip.start = clip.at = Math.min(+inputs.start.value, clip.end - SHORTEST);
  play(false);
});
inputs.end.addEventListener("input", () => {
  clip.end = clip.at = Math.max(+inputs.end.value, clip.start + SHORTEST);
  play(false);
});
for (const input of [inputs.start, inputs.end]) {
  // Let go, and the new cut plays, as in the app.
  input.addEventListener("pointerup", () => {
    if (!clip || calm.matches) return;
    clip.at = input === inputs.start ? clip.start : Math.max(clip.start, clip.end - 2);
    play(true);
  });
}
addEventListener("keydown", (e) => {
  if (e.key === "F8" && !e.repeat && !e.ctrlKey && !e.altKey && !e.metaKey) {
    e.preventDefault();
    if (!clip) demo.scrollIntoView({ block: "nearest", behavior: calm.matches ? "auto" : "smooth" });
    save();
  } else if (e.key === "Escape" && demo.contains(document.activeElement)) close();
});

const spot = (e) => {
  const box = canvas.getBoundingClientRect();
  return { x: ((e.clientX - box.left) / box.width) * W, y: ((e.clientY - box.top) / box.height) * H, by: W / box.width };
};
canvas.addEventListener("pointermove", (e) => {
  if (clip || e.pointerType === "touch") return;
  const { x, y } = spot(e);
  player = { x, y };
  playedAt = now;
});
const fire = (e) => {
  if (clip || saving || !playing) return;
  const { x, y, by } = spot(e);
  player = { x, y };
  playedAt = now;
  aims.push({ t: now, x, y });
  if (shoot(x, y, Math.max(40, 28 * by))) cheerUntil = now + 6;
  bars();
};
canvas.addEventListener("pointerdown", (e) => e.pointerType !== "touch" && e.button === 0 && fire(e));
canvas.addEventListener("click", (e) => e.pointerType === "touch" && fire(e)); // a tap, not a scroll

new IntersectionObserver(([e]) => {
  seen = e.isIntersecting;
  last = performance.now();
  run();
}).observe(canvas);
document.addEventListener("visibilitychange", () => {
  last = performance.now();
  run();
});
new ResizeObserver(() => {
  fit();
  show();
}).observe(canvas);

// The strip is already full when you get here.
while (now < HELD + 2) step(1 / 30);
fit();
play(playing);

/* The download for this computer. Without this script it stays the one for Windows. */
async function offer() {
  const agent = navigator.userAgent;
  const phone = /Android|iPhone|iPad/.test(agent) || (/Mac/.test(agent) && navigator.maxTouchPoints > 1);
  if (phone) {
    $("phone").hidden = false;
    return;
  }
  let build = "windows";
  if (/Mac/.test(agent)) {
    const more = await navigator.userAgentData?.getHighEntropyValues?.(["architecture"]).catch(() => null);
    build = more?.architecture === "x86" ? "mac-intel" : "mac-arm";
  } else if (/Linux|X11/.test(agent)) build = /Ubuntu/.test(agent) ? "ubuntu" : "appimage";
  if (build === "windows") return;
  const pick = document.querySelector(`[data-build="${build}"]`);
  const main = $("download");
  main.href = pick.href;
  main.textContent = `Download for ${build === "appimage" ? "Linux" : pick.textContent}`;
  for (const a of document.querySelectorAll("[data-build]")) a.parentElement.hidden = a === pick;
}
offer();
