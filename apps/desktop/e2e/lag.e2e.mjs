// Measures how smoothly the phone test app draws, per look: still on the Dashboard (backdrop and radar)
// and while scrolling Settings with real swipes. Motion is on, as on phones whose animations are on.
// Run: node e2e/lag.e2e.mjs [label]. Prints one line per look; changes nothing outside the test app.
import { mkdtempSync } from "node:fs";
import { join } from "node:path";
import { removeFolders, resetPhone, sleep, startPhone } from "./devices.mjs";

const label = process.argv[2] ?? "run";
const scratch = mkdtempSync(join(process.env.TEMP ?? ".", "lag-"));
const LOOKS = (process.env.LOOKS ?? "signal,aqua,glitch,error,hacker").split(",");
/** Optional CSS added after each load, to find out which effect costs the most. */
const EXTRA = process.argv[3] ?? "";

/** Frame gaps in ms while `during` runs, measured inside the page. */
async function frames(app, during) {
  await app.js(`(()=>{window.__gaps=[];let last=performance.now();window.__on=true;window.__long=[];window.__lo?.disconnect();window.__lo=new PerformanceObserver(l=>l.getEntries().forEach(e=>window.__long.push(Math.round(e.duration))));window.__lo.observe({type:"longtask"});const f=t=>{window.__gaps.push(t-last);last=t;if(window.__on)requestAnimationFrame(f)};requestAnimationFrame(f)})()`);
  await during();
  const gaps = await app.js(`(()=>{window.__on=false;return window.__gaps.slice(1)})()`);
  gaps.long = await app.js(`window.__long`);
  return gaps;
}

function summary(gaps) {
  const sorted = [...gaps].sort((a, b) => a - b);
  const total = gaps.reduce((a, b) => a + b, 0);
  const p95 = sorted[Math.floor(sorted.length * 0.95)] ?? 0;
  const janky = gaps.filter((gap) => gap > 34).length;
  const long = gaps.long ?? [];
  return `long tasks ${long.length} (${long.reduce((a, b) => a + b, 0)} ms), fps ${(1000 * gaps.length / total).toFixed(1)}, p95 ${p95.toFixed(0)} ms, over 34 ms ${(100 * janky / gaps.length).toFixed(0)}%`;
}

resetPhone();
const app = await startPhone(scratch);
try {
  // Through the app's own command: typing with `adb input` sometimes did not reach the field, and the
  // runs then measured the first screen instead of the app.
  await app.invoke("create_profile", { username: "lagtest" });
  await app.js("location.reload()");
  await sleep(5000);
  if (!(await app.js(`!!document.querySelector(".shell")`))) throw new Error("the app did not open after making the profile");
  for (const look of LOOKS) {
    await app.send("Emulation.setEmulatedMedia", { features: [{ name: "prefers-reduced-motion", value: "no-preference" }] });
    await app.js(`localStorage.setItem("finalhope-theme", ${JSON.stringify(look)}); location.reload()`);
    await sleep(6000);
    // A constructed sheet: the app's content policy blocks a <style> element added this way.
    if (EXTRA) await app.js(`(()=>{const s=new CSSStyleSheet();s.replaceSync(${JSON.stringify(EXTRA)});document.adoptedStyleSheets=[s]})()`);
    const drawing = () => app.js(`[...document.querySelectorAll("[data-renderer]")].map((e) => e.dataset.renderer + (getComputedStyle(e.querySelector("canvas") ?? e).visibility === "hidden" ? "-hidden" : "")).join("+") || "none"`);
    for (let i = 0; i < 40 && !(await drawing()).includes("webgl"); i++) await sleep(500);
    if (!(await app.js(`!!document.querySelector(".shell")`))) throw new Error("not in the app");
    const atStart = await drawing();
    const still = await frames(app, () => sleep(4000));
    // Taps on an empty part of the Dashboard: each one starts a wave in the cipher field.
    const tapping = await frames(app, async () => {
      for (let i = 0; i < 6; i++) {
        await app.send("Input.dispatchTouchEvent", { type: "touchStart", touchPoints: [{ x: 60 + 40 * i, y: 520 }] });
        await app.send("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] });
        await sleep(500);
      }
    });
    await app.press("Settings");
    await sleep(1500);
    const scrolling = await frames(app, async () => {
      // Chrome's own touch scroll gesture: real scrolling without starting a program on the phone each time.
      for (let i = 0; i < 3; i++) {
        const playing = app.js(`new Promise((r) => setTimeout(() => r(document.querySelector(".backdrop")?.dataset.playing + "/" + document.documentElement.dataset.scrolling), 120))`);
        await app.send("Input.synthesizeScrollGesture", { x: 180, y: 300, yDistance: -500, speed: 1600, gestureSourceType: "touch" });
        if (i === 0) console.log("during scroll, backdrop playing/scrolling:", await playing);
        await app.send("Input.synthesizeScrollGesture", { x: 180, y: 300, yDistance: 500, speed: 1600, gestureSourceType: "touch" });
      }
    });
    const renderer = await drawing();
    console.log(`${label} ${look} (${atStart} / ${renderer}) | Dashboard still: ${summary(still)} | tapping: ${summary(tapping)} | Settings scrolling: ${summary(scrolling)}`);
    await app.press("Dashboard");
  }
} finally {
  await app.stop();
  removeFolders([scratch]);
}
