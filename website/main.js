/* Themes: the same five looks as the app. Kept in this browser only. */
const THEMES = ["signal", "aqua", "glitch", "error", "hacker"];
const css = () => getComputedStyle(document.documentElement);
const signalRgb = () => css().getPropertyValue("--signal-rgb").trim() || "61,240,138";
const ink = () => css().getPropertyValue("--ink").trim() || "#e3f7ea";
{
  let saved = "signal";
  try { saved = localStorage.getItem("finalhope-theme") || "signal"; } catch {}
  document.documentElement.dataset.theme = THEMES.includes(saved) ? saved : "signal";
}

"use strict";
const calm = matchMedia("(prefers-reduced-motion: reduce)").matches;
const $ = (id) => document.getElementById(id);
const GLYPHS = "0123456789abcdef#$%&*+=<>/?";
const anyGlyph = () => GLYPHS[(Math.random() * GLYPHS.length) | 0];

/** Turns noise into `text`, from left to right. The newest call wins. */
const runs = new WeakMap();
function decode(element, text, ms) {
  const run = {};
  runs.set(element, run);
  if (calm) { element.textContent = text; return Promise.resolve(); }
  return new Promise((done) => {
    const start = performance.now();
    const step = (now) => {
      if (runs.get(element) !== run) return done();
      const ready = Math.floor(Math.min(1, (now - start) / ms) * text.length);
      element.textContent = text.slice(0, ready) + [...text.slice(ready, ready + 14)].map((c) => (c === " " ? c : anyGlyph())).join("");
      if (ready < text.length) requestAnimationFrame(step); else done();
    };
    requestAnimationFrame(step);
  });
}

/* The field: cipher text that a passing radio wave turns into a message. */
{
  const canvas = $("field");
  const paint = canvas.getContext("2d");
  const LEVELS = 10;
  const NOTES = ["we are safe", "water at the school", "bridge is closed", "bring batteries", "see you at 6", "all here, all fine"];
  let cell, columns, rows, chars, heat, locked, atlas, scale, frame = 0, last = 0, note = 0, visible = true;
  const RIPPLE = 190, RIPPLE_MS = 900;
  let waves = [], ripples = [];

  function build() {
    const box = canvas.getBoundingClientRect();
    scale = Math.min(devicePixelRatio || 1, 2);
    cell = box.width < 700 ? 15 : 18;
    canvas.width = box.width * scale;
    canvas.height = box.height * scale;
    columns = Math.ceil(box.width / cell);
    rows = Math.ceil(box.height / cell);
    chars = Array.from({ length: columns * rows }, anyGlyph);
    heat = new Float32Array(columns * rows);
    locked = new Float64Array(columns * rows);
    atlas = new Map();
  }
  // A new theme draws new tiles.
  addEventListener("themechange", () => { atlas = new Map(); if (calm) draw(0, 0); });
  function glyph(char, level) {
    const key = char + level;
    let tile = atlas.get(key);
    if (!tile) {
      tile = document.createElement("canvas");
      tile.width = tile.height = cell * scale;
      const p = tile.getContext("2d");
      p.font = `${level > 7 ? 700 : 400} ${cell * 0.74 * scale}px "Martian Mono", Consolas, monospace`;
      p.textAlign = "center";
      p.textBaseline = "middle";
      p.fillStyle = level > 8 ? ink() : `rgba(${signalRgb()},${0.19 + (level / LEVELS) * 0.81})`;
      p.fillText(char, tile.width / 2, tile.height / 2);
      atlas.set(key, tile);
    }
    return tile;
  }
  /** Sends a wave from a point, and leaves a message where it passes. */
  function send(x, y) {
    const text = NOTES[note++ % NOTES.length];
    const small = columns * cell < 1150;
    const column = small
      ? 1 + ((Math.random() * Math.max(1, columns - text.length - 2)) | 0)
      : Math.min(columns - text.length - 2, Math.floor(columns * (0.6 + Math.random() * 0.2)));
    const row = small ? rows - 5 - ((Math.random() * 5) | 0) : 3 + ((Math.random() * (rows - 8)) | 0);
    waves.push({ x, y, r: 0, at: Math.max(0, row) * columns + Math.max(0, column), text });
    if (waves.length > 4) waves.shift();
  }
  /** The pointer leaves small ripples behind, like a finger drawn through water. */
  function ripple(x, y) {
    ripples.push({ x, y, age: 0 });
    if (ripples.length > 14) ripples.shift();
  }
  function draw(now, ms) {
    const width = 110;
    for (const wave of waves) wave.r += ms * 0.34;
    for (const one of ripples) one.age += ms / RIPPLE_MS;
    waves = waves.filter((wave) => wave.r < Math.hypot(columns, rows) * cell);
    ripples = ripples.filter((one) => one.age < 1);
    const cooling = Math.pow(0.93, ms / 33);
    paint.clearRect(0, 0, canvas.width, canvas.height);
    for (let i = 0; i < chars.length; i++) {
      const x = (i % columns) * cell, y = ((i / columns) | 0) * cell;
      let dx = 0, dy = 0;
      heat[i] *= cooling;
      for (const wave of waves) {
        const away = Math.hypot(x - wave.x, y - wave.y) || 1;
        const gap = wave.r - away;
        if (gap < 0 || gap > width) continue;
        const force = (1 - gap / width) * Math.max(0.5, 1 - wave.r / 1800);
        heat[i] = Math.max(heat[i], force * 0.85);
        // The shock pushes the characters outwards, and they swing back.
        const push = Math.sin((gap / width) * Math.PI * 2) * force * cell * 0.7;
        dx += ((x - wave.x) / away) * push;
        dy += ((y - wave.y) / away) * push;
        const place = i - wave.at;
        if (place >= 0 && place < wave.text.length) { chars[i] = wave.text[place]; locked[i] = now + 7000; }
        else if (locked[i] < now && Math.random() < 0.25) chars[i] = anyGlyph();
      }
      for (const one of ripples) {
        const ox = x - one.x, oy = y - one.y;
        if (ox > RIPPLE || ox < -RIPPLE || oy > RIPPLE || oy < -RIPPLE) continue;
        const away = Math.hypot(ox, oy) || 1;
        const gap = Math.abs(one.age * RIPPLE - away);
        if (gap > 44) continue;
        const force = (1 - gap / 44) * (1 - one.age);
        heat[i] = Math.max(heat[i], force * 0.75);
        const push = Math.sin(now / 55 + away / 9) * force * cell * 0.42;
        dx += (ox / away) * push;
        dy += (oy / away) * push;
      }
      const most = cell * 0.8;
      dx = Math.max(-most, Math.min(most, dx));
      dy = Math.max(-most, Math.min(most, dy));
      const level = locked[i] > now ? LEVELS - 1 : Math.min(LEVELS - 2, Math.round(heat[i] * LEVELS));
      paint.drawImage(glyph(chars[i], level), (x + dx) * scale, (y + dy) * scale);
    }
  }
  // Touch screens are mostly phones: about 30 frames a second keeps scrolling smooth there.
  const busy = matchMedia("(pointer: coarse)").matches ? 30 : 12;
  function loop(now) {
    frame = 0;
    // Full speed only while something moves.
    if (now - last > (ripples.length || waves.length ? busy : 60)) { draw(now, Math.min(50, now - last)); last = now; }
    run();
  }
  function run() {
    if (!frame && visible && !calm && !document.hidden) frame = requestAnimationFrame(loop);
  }
  function begin() {
    build();
    const { width, height } = canvas.getBoundingClientRect();
    waves = [];
    send(width * 0.5, height * 0.75);
    if (calm) {
      const { at, text } = waves[0];
      waves = [];
      [...text].forEach((c, i) => { chars[at + i] = c; locked[at + i] = Infinity; });
      draw(0, 0);
    }
    run();
  }
  canvas.addEventListener("pointerdown", (event) => {
    const box = canvas.getBoundingClientRect();
    if (!calm) send(event.clientX - box.left, event.clientY - box.top);
  });
  // Listens on the whole section, so the ripples also follow the pointer over the text.
  let trail;
  canvas.parentElement.addEventListener("pointermove", (event) => {
    // A finger moving on a phone is scrolling: ripples there only cost frames.
    if (calm || event.pointerType !== "mouse") return;
    const box = canvas.getBoundingClientRect();
    const x = event.clientX - box.left, y = event.clientY - box.top;
    if (trail && Math.hypot(x - trail.x, y - trail.y) < 26) return;
    trail = { x, y };
    ripple(x, y);
  }, { passive: true });
  new IntersectionObserver(([entry]) => { visible = entry.isIntersecting; run(); }).observe(canvas);
  document.addEventListener("visibilitychange", run);
  let width = innerWidth;
  addEventListener("resize", () => { if (innerWidth !== width) { width = innerWidth; begin(); } });
  setInterval(() => {
    if (!visible || document.hidden || calm || waves.length) return;
    const box = canvas.getBoundingClientRect();
    send(Math.random() * box.width, box.height * (0.5 + Math.random() * 0.5));
  }, 3500);
  document.fonts.load('700 16px "Martian Mono"').catch(() => {}).then(begin);
}

/* The demo: real encryption in the browser, sent nowhere. */
{
  const form = $("demo");
  const hold = (ms) => new Promise((r) => setTimeout(r, calm ? 0 : ms));
  let turn = 0;
  form.addEventListener("submit", async (event) => {
    event.preventDefault();
    const text = $("plain").value.trim();
    if (!text) { $("state").textContent = "Write a message first."; return $("plain").focus(); }
    const mine = ++turn;
    form.classList.remove("sent", "flying");
    $("opened").textContent = "Waiting for a message";
    $("state").textContent = "";
    const key = await crypto.subtle.generateKey({ name: "AES-GCM", length: 256 }, false, ["encrypt", "decrypt"]);
    const iv = crypto.getRandomValues(new Uint8Array(12));
    const sealed = await crypto.subtle.encrypt({ name: "AES-GCM", iv }, key, new TextEncoder().encode(text));
    await decode($("cipher"), [...new Uint8Array(sealed)].map((b) => b.toString(16).padStart(2, "0")).join(" "), 700);
    if (mine !== turn) return;
    form.classList.add("flying");
    await hold(900);
    const opened = new TextDecoder().decode(await crypto.subtle.decrypt({ name: "AES-GCM", iv }, key, sealed));
    if (mine !== turn) return;
    form.classList.add("sent");
    await decode($("opened"), opened, 600);
    if (mine === turn) $("state").textContent = "Delivered";
  });
}

/* The carried message follows the scroll. */
{
  const section = $("carry"), line = $("done"), letter = $("letter");
  const steps = [...$("steps").children];
  const long = line.getTotalLength();
  const move = () => {
    const box = section.getBoundingClientRect();
    const seen = calm ? 1 : Math.min(1, Math.max(0, -(box.top - 68) / (box.height - innerHeight)));
    // It rests with Ravi in the middle of the way.
    const way = seen < 0.4 ? (seen / 0.4) * 0.5 : seen < 0.6 ? 0.5 : 0.5 + Math.min(1, (seen - 0.6) / 0.3) * 0.5;
    const at = line.getPointAtLength(way * long);
    letter.setAttribute("transform", `translate(${at.x} ${at.y})`);
    line.style.strokeDashoffset = 1 - way;
    const on = seen < 0.3 ? 0 : seen < 0.62 ? 1 : 2;
    steps.forEach((step, i) => step.classList.toggle("on", i === on));
  };
  if (!calm) section.classList.add("live");
  let waiting = false;
  addEventListener("scroll", () => {
    if (waiting) return;
    waiting = true;
    requestAnimationFrame(() => { waiting = false; move(); });
  }, { passive: true });
  addEventListener("resize", move);
  move();
}

/* Short glitches: on arrival, now and then, and under the pointer. */
{
  const title = document.querySelector(".glitch");
  const hit = () => {
    if (calm || document.hidden) return;
    title.classList.remove("on");
    void title.offsetWidth;
    title.classList.add("on");
  };
  title.addEventListener("animationend", (event) => { if (event.target === title && !event.pseudoElement) title.classList.remove("on"); });
  title.parentElement.addEventListener("pointerenter", hit);
  setTimeout(hit, 500);
  setInterval(hit, 9000);

  // Headings decode once, when they come into view. Screen readers get the real text at once.
  const seen = new IntersectionObserver((entries) => {
    for (const { isIntersecting, target } of entries) {
      if (!isIntersecting) continue;
      seen.unobserve(target);
      decode(target, target.getAttribute("aria-label"), 600);
    }
  }, { rootMargin: "0px 0px -12% 0px" });
  for (const heading of document.querySelectorAll("h2")) {
    heading.setAttribute("aria-label", heading.textContent);
    if (!calm) seen.observe(heading);
  }
}

/* Choosing a menu item: the page is wiped, jumps, and is uncovered. */
{
  const sweep = $("sweep");
  const links = [...document.querySelectorAll("nav a")];
  const wait = (ms) => new Promise((r) => setTimeout(r, ms));
  let busy = false;
  for (const link of links) {
    link.addEventListener("click", async (event) => {
      if (calm || event.ctrlKey || event.metaKey || event.shiftKey) return;
      event.preventDefault();
      if (busy) return;
      busy = true;
      const target = document.querySelector(link.hash);
      decode(link, link.dataset.name ??= link.textContent, 300);
      sweep.className = "sweep in";
      await wait(370);
      history.pushState(null, "", link.hash);
      target.scrollIntoView({ behavior: "instant" });
      target.tabIndex = -1;
      target.focus({ preventScroll: true });
      await wait(40);
      sweep.className = "sweep out";
      await wait(450);
      sweep.className = "sweep";
      busy = false;
    });
  }
  // The menu marks the part that is in the middle of the screen.
  const parts = new IntersectionObserver((entries) => {
    for (const { isIntersecting, target } of entries) {
      const link = links.find(({ hash }) => hash === `#${target.id}`);
      if (isIntersecting) link.setAttribute("aria-current", "true");
      else link.removeAttribute("aria-current");
    }
  }, { rootMargin: "-50% 0px -50% 0px" });
  for (const { hash } of links) parts.observe(document.querySelector(hash));
}

/* The terminal answers from a fixed list. Nothing typed is ever run. */
{
  const lines = $("lines");
  const print = (text, kind = "") => {
    const line = document.createElement("p");
    line.className = kind;
    line.textContent = text;
    lines.append(line);
    while (lines.children.length > 60) lines.firstChild.remove();
    lines.scrollTop = lines.scrollHeight;
    return line;
  };
  const answers = {
    help: () => "Commands: " + Object.keys(answers).join(", "),
    links: () => "Local Wi-Fi: 1.1 to 1.7 MB a second, files up to 100 MB\nBluetooth: 1 to 4 KB a second, files up to 1 MB\nInternet: Wi-Fi or mobile data, while both are online",
    security: () => "Messages: Olm, through vodozemac\nConnections: Noise, through snow\nIdentity: Ed25519 keys, kept on your device\nIndependent review: not done yet",
    limits: () => "Over the internet, both people must be online at the same time.\nTested with one PC and one phone.\nIt does not replace emergency services.",
    verify: () => `Windows SHA-256\n${$("h1").textContent}\nAndroid SHA-256\n${$("h2").textContent}`,
    seal: () => "Sealed: " + [...crypto.getRandomValues(new Uint8Array(24))].map((b) => b.toString(16).padStart(2, "0")).join("") + "\nThat was random data. Use “Try it” to seal your own words.",
    clear: () => { lines.replaceChildren(); return ""; },
  };
  const ask = (input) => {
    const name = input.trim().toLowerCase();
    if (!name) return;
    print("> " + input.trim(), "typed");
    const answer = Object.hasOwn(answers, name) ? answers[name]() : "Unknown command. Type help to see the commands.";
    if (answer) decode(print(answer), answer, Math.min(700, answer.length * 6)).then(() => { lines.scrollTop = lines.scrollHeight; });
  };
  $("ask").addEventListener("submit", (event) => {
    event.preventDefault();
    ask($("command").value);
    $("command").value = "";
  });
  for (const name of Object.keys(answers)) {
    const button = document.createElement("button");
    button.type = "button";
    button.textContent = name;
    button.addEventListener("click", () => ask(name));
    $("commands").append(button);
  }
}

/* Every press breaks the picture: shards of cipher text fly off, and a ring runs out. */
if (!calm) {
  const canvas = $("shards");
  const paint = canvas.getContext("2d");
  let shards = [], rings = [], frame = 0, last = 0;
  const size = () => { canvas.width = innerWidth; canvas.height = innerHeight; };
  const draw = (now) => {
    const ms = Math.max(0, Math.min(50, now - last));
    last = now;
    paint.clearRect(0, 0, canvas.width, canvas.height);
    shards = shards.filter((one) => (one.life -= ms / one.ms) > 0);
    rings = rings.filter((one) => (one.r += ms * 0.7) < 420);
    paint.font = "600 15px 'Martian Mono', Consolas, monospace";
    for (const one of shards) {
      one.x += one.dx * ms;
      one.y += one.dy * ms;
      one.dy += ms * 0.0006;
      paint.globalAlpha = one.life;
      // Two shifted copies in red and blue give the look of a bad signal.
      for (const [shift, colour] of [[-2, "#ff4d6d"], [2, "#4de1ff"], [0, "#3df08a"]]) {
        paint.fillStyle = colour;
        paint.fillText(Math.random() < 0.1 ? anyGlyph() : one.char, one.x + shift, one.y);
      }
    }
    for (const { x, y, r } of rings) {
      paint.globalAlpha = (1 - r / 420) * 0.8;
      for (let i = 0; i < 3; i++) {
        paint.strokeStyle = ["#ff4d6d", "#3df08a", "#4de1ff"][i];
        paint.beginPath();
        paint.arc(x, y, r + i * 3, 0, Math.PI * 2);
        paint.stroke();
      }
    }
    paint.globalAlpha = 1;
    frame = shards.length || rings.length ? requestAnimationFrame(draw) : 0;
  };
  addEventListener("resize", size);
  size();
  addEventListener("pointerdown", ({ clientX: x, clientY: y, pointerType }) => {
    for (let i = 0; i < (pointerType === "mouse" ? 22 : 9); i++) {
      const way = Math.random() * Math.PI * 2, speed = 0.08 + Math.random() * 0.34;
      shards.push({ x, y, dx: Math.cos(way) * speed, dy: Math.sin(way) * speed, char: anyGlyph(), life: 1, ms: 450 + Math.random() * 500 });
    }
    shards = shards.slice(-140);
    rings.push({ x, y, r: 4 });
    if (!frame) { last = performance.now(); frame = requestAnimationFrame(draw); }
  });

  // Parts of the page arrive torn and snap together, once each.
  const torn = new IntersectionObserver((entries) => {
    for (const { isIntersecting, target } of entries) {
      if (!isIntersecting) continue;
      torn.unobserve(target);
      target.classList.add("tear");
      target.addEventListener("animationend", (event) => { if (event.target === target) target.classList.remove("tear"); });
    }
  }, { rootMargin: "0px 0px -18% 0px" });
  for (const part of document.querySelectorAll(".demo,.compare article,.features,.limits li,.terminal,.files article,.start")) torn.observe(part);

  // Names decode again under the pointer and when opened.
  for (const name of document.querySelectorAll("summary,.commands button,.compare h3")) {
    const text = name.textContent;
    name.setAttribute("aria-label", text);
    name.addEventListener("pointerenter", () => decode(name, text, 260));
  }
}

/* The strip at the bottom shows where you are. All of its values are real. */
{
  const parts = [...document.querySelectorAll("main > section")];
  let point = "x0000 y0000", waiting = false, part = "";
  const pad = (number) => String(Math.round(number)).padStart(4, "0");
  const show = () => {
    waiting = false;
    const room = document.documentElement.scrollHeight - innerHeight;
    $("depth").textContent = `${Math.round((room > 0 ? scrollY / room : 0) * 100)}%`;
    $("point").textContent = point;
    const now = parts.findLast((one) => one.getBoundingClientRect().top < innerHeight / 2)?.id || "start";
    if (now !== part) decode($("where"), part = now, 260);
  };
  const ask = () => { if (!waiting) { waiting = true; requestAnimationFrame(show); } };
  addEventListener("scroll", ask, { passive: true });
  addEventListener("pointermove", (event) => { point = `x${pad(event.clientX)} y${pad(event.clientY)}`; ask(); }, { passive: true });
  const tick = () => { $("clock").textContent = new Date().toISOString().slice(11, 19) + " UTC"; };
  setInterval(tick, 1000);
  tick();
  show();
}

for (const button of document.querySelectorAll("[data-copy]")) {
  button.addEventListener("click", async () => {
    const ok = await navigator.clipboard.writeText($(button.dataset.copy).textContent).then(() => true, () => false);
    button.textContent = ok ? "Copied" : "Select it and copy by hand";
    setTimeout(() => { button.textContent = "Copy fingerprint"; }, 2500);
  });
}

/* Version history: one tab for each system. Arrow keys move between them. */
{
  const tabs = [...document.querySelectorAll('.tabs [role="tab"]')];
  const choose = (tab) => {
    for (const one of tabs) {
      const on = one === tab;
      one.setAttribute("aria-selected", String(on));
      one.tabIndex = on ? 0 : -1;
      document.getElementById(one.getAttribute("aria-controls")).hidden = !on;
    }
  };
  for (const tab of tabs) {
    tab.addEventListener("click", () => choose(tab));
    tab.addEventListener("keydown", (event) => {
      const step = { ArrowRight: 1, ArrowLeft: -1 }[event.key];
      if (!step) return;
      const next = tabs[(tabs.indexOf(tab) + step + tabs.length) % tabs.length];
      choose(next);
      next.focus();
    });
  }
}

/* The theme button cycles through the looks. */
{
  const button = document.getElementById("theme");
  const show = () => { button.textContent = `◐ ${document.documentElement.dataset.theme}`; button.setAttribute("aria-label", `Theme: ${document.documentElement.dataset.theme}. Change`); };
  show();
  button.addEventListener("click", () => {
    const next = THEMES[(THEMES.indexOf(document.documentElement.dataset.theme) + 1) % THEMES.length];
    document.documentElement.dataset.theme = next;
    try { localStorage.setItem("finalhope-theme", next); } catch {}
    show();
    dispatchEvent(new Event("themechange"));
  });
}

/* The logo video has no sound. With reduced motion it stays on its first picture. */
{
  const video = document.querySelector(".logo-video");
  if (video) {
    video.muted = true;
    if (matchMedia("(prefers-reduced-motion: reduce)").matches) { video.removeAttribute("autoplay"); video.pause(); }
  }
}

// Live download count: every file ever downloaded from the GitHub releases, phones and
// computers. Checked again each minute; hidden if GitHub can't be reached.
(() => {
  const box = document.getElementById("downloads");
  if (!box) return;
  const total = document.getElementById("downloads-total");
  const text = document.getElementById("downloads-text");
  const count = async () => {
    try {
      const reply = await fetch("https://api.github.com/repos/kosandra0/Final-Hope/releases?per_page=100");
      if (!reply.ok) return;
      let windows = 0;
      let android = 0;
      for (const release of await reply.json()) {
        for (const asset of release.assets ?? []) {
          if (asset.name.endsWith(".apk")) android += asset.download_count;
          else if (asset.name.endsWith(".exe")) windows += asset.download_count;
        }
      }
      total.textContent = (windows + android).toLocaleString();
      text.textContent = `downloads so far: ${android.toLocaleString()} for Android, ${windows.toLocaleString()} for Windows`;
      box.hidden = false;
    } catch {
      /* offline: leave it hidden */
    }
  };
  count();
  setInterval(count, 60000);
})();
