import { useEffect, useRef } from "react";

/**
 * Event motions, adapted from the owner's "glitch-themed UI motions" (Motion Lab): each one is drawn on a
 * canvas in the current look's colours. A motion repeats every LOOP_MS; reduced motion shows one still frame.
 */
export type MotionKind =
  | "breach" // app launch
  | "relay" // a message or voice note is being sent
  | "error" // the connection dropped
  | "ghost" // looking for nearby devices
  | "stream" // receiving encrypted data
  | "phase" // connecting
  | "loss" // a message could not be delivered
  | "mesh" // nearby devices linked
  | "granted" // a contact was verified
  | "overload";

const IDS: Record<MotionKind, number> = {
  breach: 0, relay: 1, error: 2, ghost: 3, stream: 4, phase: 5, loss: 6, mesh: 7, granted: 8, overload: 9,
};
/** Which look colour each motion takes. */
const TONES: Record<MotionKind, "--fh-aqua" | "--fh-green" | "--fh-red"> = {
  breach: "--fh-aqua", relay: "--fh-green", error: "--fh-red", ghost: "--fh-aqua", stream: "--fh-green",
  phase: "--fh-aqua", loss: "--fh-red", mesh: "--fh-aqua", granted: "--fh-green", overload: "--fh-red",
};
export const LABELS: Record<MotionKind, string> = {
  breach: "SIGNAL ESTABLISHED", relay: "TRANSMITTING", error: "CONNECTION LOST", ghost: "SCANNING",
  stream: "DECRYPTING", phase: "SYNCING", loss: "DELIVERY FAILED", mesh: "MESH ACTIVE",
  granted: "SECURE CHANNEL", overload: "OVERLOAD",
};
export const LOOP_MS = 6000;
/** Small motions don't need more on a slow phone. */
const FPS = 30;

/** A CSS colour as #rrggbb, so the drawing can add a hex alpha to it. */
function hex(css: string, fallback: string): string {
  const probe = document.createElement("canvas").getContext("2d");
  if (!probe) return fallback;
  probe.fillStyle = fallback;
  probe.fillStyle = css.trim() || fallback;
  const value = String(probe.fillStyle);
  return /^#[0-9a-f]{6}$/i.test(value) ? value : fallback;
}

function colours(kind: MotionKind) {
  const style = getComputedStyle(document.documentElement);
  return {
    color: hex(style.getPropertyValue(TONES[kind]), "#4de1ff"),
    cyan: hex(style.getPropertyValue("--fh-aqua"), "#00ecff"),
    red: hex(style.getPropertyValue("--fh-red"), "#ff294b"),
    font: getComputedStyle(document.body).fontFamily || "sans-serif",
  };
}

/**
 * The owner's drawing routine (motions.ts `draw`), kept in shape. Changes: the look's colours and fonts
 * instead of fixed ones; `mini` draws on a clear background so it sits inside a message or a title.
 */
export function draw(c: CanvasRenderingContext2D, kind: MotionKind, t: number, mini: boolean) {
  const id = IDS[kind];
  const { color, cyan, red, font } = colours(kind);
  const { sin, cos, PI, abs, floor, pow } = Math;
  const tau = 2 * PI, w = c.canvas.width, h = c.canvas.height, a = t * tau;
  const s = mini ? Math.min(w, h) / 200 : Math.min(w / 1000, h / 530), W = w / s, H = h / s;
  const rand = (i: number) => { const v = sin(i * 345.32 + 8) * 9400; return v - floor(v); };
  c.setTransform(1, 0, 0, 1, 0, 0);
  c.clearRect(0, 0, w, h);
  c.setTransform(s, 0, 0, s, w / 2, h / 2);
  if (!mini) { c.fillStyle = "#03090f"; c.fillRect(-W / 2, -H / 2, W, H); }
  const line = (x: number, y: number, X: number, Y: number, col = color, size = 2) => {
    c.strokeStyle = col; c.lineWidth = size; c.beginPath(); c.moveTo(x, y); c.lineTo(X, Y); c.stroke();
  };
  const circle = (x: number, y: number, r: number, size = 2, col = color, end = tau, start = 0) => {
    c.beginPath(); c.arc(x, y, r, start, end);
    if (size) { c.strokeStyle = col; c.lineWidth = size; c.stroke(); } else { c.fillStyle = col; c.fill(); }
  };
  const text = (str: string, y: number, size: number, col: string, x = 0, bold = false) => {
    c.font = `${bold ? 900 : 500} ${size}px ${font}`; c.fillStyle = col; c.textAlign = "center"; c.fillText(str, x, y);
  };
  const glow = (x: number, y: number, r: number, alpha: number) => {
    const g = c.createRadialGradient(x, y, 0, x, y, r);
    g.addColorStop(0, color); g.addColorStop(1, color + "00");
    c.globalAlpha = alpha; c.fillStyle = g; c.fillRect(x - r, y - r, r * 2, r * 2); c.globalAlpha = 1;
  };
  glow(0, 0, mini ? 95 : 460, mini ? 0.18 : 0.105);
  if (!mini) {
    c.globalAlpha = 0.05;
    for (let x = 0; x < W / 2; x += 44) { line(x, -H / 2, x, H / 2, color, 1); line(-x, -H / 2, -x, H / 2, color, 1); }
    for (let y = -floor(H / 88) * 44; y < H / 2; y += 44) line(-W / 2, y, W / 2, y, color, 1);
    for (let i = 0; i < 200; i++) {
      c.globalAlpha = 0.12 + 0.5 * rand(i); const n = rand(i + 14) * 2.6; c.fillStyle = color;
      c.fillRect((rand(i + 1) - 0.5) * W, (((rand(i + 3) + t) % 1) - 0.5) * H, n, n);
    }
    c.globalAlpha = 1;
  }
  const tick = floor(t * 48), j = rand(tick), shake = j > 0.72 ? (j - 0.84) * 100 : 0;
  if (id === 0 && !mini) {
    glow(-410, 110, 260, 0.19); glow(410, 120, 260, 0.19);
    c.fillStyle = color;
    for (let row = 0; row < 55; row++) {
      const z = row / 54; c.globalAlpha = 0.12 + 0.62 * pow(1 - z, 2) + 0.22 * pow(sin(z * 10), 6);
      for (let x = -W / 2; x < W / 2; x += 4 + z * 4) {
        const y = 132 + z * z * 220 + sin(x * 0.008 + a + z * 5) * 37 + cos(x * 0.012 - z * 6 - a) * 20 + cos(x * 0.005) * 42 + sin(z * 7 + a) * 25;
        const d = 1.5 + z * 0.6; c.fillRect(x, y, d, d);
      }
    }
    c.globalAlpha = 1;
    c.save(); c.translate(0, -24); c.transform(1, 0, -0.13, 1, 0, 0);
    const logo = (x: number, y: number, col: string) => text("FINAL HOPE", y + 37, 106, col, x, true);
    logo(-6, 1, cyan); logo(6, 2, red); logo(0, 0, "#f3fcff");
    for (let n = 0; n < 13; n++) {
      const y = rand(n + tick) * 86 - 45, dx = (rand(n * 3 + tick) - 0.5) * (shake ? 100 : 32);
      c.save(); c.beginPath(); c.rect(-470, y, 940, 1 + rand(n + 2) * 6); c.clip(); c.clearRect(-470, -60, 940, 120);
      logo(dx - 8, 0, cyan); logo(dx + 9, 0, red); logo(dx, 0, "#edfcff"); c.restore();
    }
    c.restore();
    for (let i = 0; i < 90; i++) {
      const x = (rand(i + tick) - 0.5) * 980, y = (rand(i * 2 + tick) - 0.5) * 164 - 20;
      c.globalAlpha = rand(i) * 0.85; line(x, y, x + rand(i + 5) * 55, y, i % 4 ? cyan : red, rand(i + 2) * 3);
    }
    c.globalAlpha = 1;
  } else {
    c.save(); if (mini) c.scale(0.32, 0.32);
    switch (id) {
      case 0: for (let i = 0; i < 70; i++) { const x = rand(i) * 450 - 260, y = rand(i + 4) * 230 - 115; line(x, y, x + rand(i + 6) * 160, y, i % 4 ? color : red, rand(i) * 12); } break;
      case 1: for (let x = -390; x < 391; x += 9) { const m = 6 + 125 * pow(cos(x * 0.018 - a), 4) * (0.35 + rand(x + tick)) * (1 - abs(x) / 420); line(x, -m, x, m, color, 5); glow(x, 0, m, 0.05); } break;
      case 2: c.translate(shake, 0); for (const k of [-1, 1]) { line(0, -130, k * 140, 105, color, 10); line(0, -125, k * 140, 105, "#fff7f7", 2); } line(-140, 105, 140, 105, color, 10); line(0, -53, 0, 34, color, 17); circle(0, 69, 10, 0); glow(0, 0, 200, 0.13 + 0.14 * sin(a * 4)); break;
      case 3: for (let r = 45; r <= 180; r += 45) circle(0, 0, r, 2, color + "88"); for (let n = 0; n < 120; n++) { c.globalAlpha = 1 - n / 120; line(0, 0, 180 * cos(a - n * 0.01), 180 * sin(a - n * 0.01), color, 2); } c.globalAlpha = 1; for (let i = 0; i < 8; i++) { const x = rand(i) * 200 - 100, y = rand(i + 12) * 200 - 100; circle(x, y, 5, 0); circle(x, y, 6 + 8 * ((t * 3 + i * 0.4) % 1)); } break;
      case 4: for (let i = -24; i < 25; i++) { for (let k = 0; k < 19; k++) { const span = mini ? 600 : H; const y = (((rand(i) + t) * span + k * 25) % span) - span / 2; c.globalAlpha = (k + 1) / 19; text(rand(k + i + tick) > 0.5 ? "0" : "1", y, mini ? 32 : 20, k === 18 ? "#fff" : color, i * 20); } } c.globalAlpha = 1; break;
      case 5: for (let k = 0; k < 18; k++) { c.save(); c.rotate(a + k * 0.15); c.scale(1, 0.55 + 0.25 * sin(a * 2 + k * 0.2)); circle(20 * cos(a + k * 0.2), 0, 145 + 18 * sin(a * 3 + k), 3, k % 3 ? color : red); c.restore(); } break;
      case 6: for (let n = 0; n < 26; n++) { const d = pow(sin(a * 2 + n * 0.06), 8) * (rand(n + tick) - 0.5) * 400; c.fillStyle = color; c.fillRect(-150 + d, n * 8 - 100, 300, 7); c.fillStyle = "#26050a"; c.fillRect(-145 + d, n * 8 - 100, 290, 5); if (n < 13) for (const k of [-1, 1]) line(d + k * (144 - n * 11), n * 8 - 100, d + k * (133 - n * 11), n * 8 - 92, color, 8); } break;
      case 7: { const points = Array.from({ length: 26 }, (_, i): [number, number] => [rand(i) * 600 - 300 + 22 * sin(i + a), rand(i + 34) * 300 - 150 + 22 * cos(i + a)]); for (const [x, y] of points) { for (const [X, Y] of points) if (Math.hypot(X - x, Y - y) < 135) line(x, y, X, Y, color + "77"); circle(x, y, 6, 0); glow(x, y, 32, 0.5); } break; }
      case 8: { const open = Math.min(1, Math.max(0, 2 * sin(a) - 0.1)); circle(0, 0, 164, 3, color, a + 5, a); circle(0, -37 - open * 48, 58, 12, color, tau, PI); line(-58, -37 - open * 48, -58, 0, color, 12); line(58, -37 - open * 48, 58, -48 * open, color, 12); c.fillStyle = color; c.fillRect(-87, -10, 174, 113); circle(0, 37, 15, 0, "#041719"); line(0, 40, 0, 75, "#041719", 11); break; }
      case 9: c.translate(shake, shake * 0.4); for (let i = 0; i < 200; i++) { const b = (i * tau) / 200 + a, r = 95 + rand(i + tick) * 45; line(r * sin(b), r * cos(b), r * 1.3 * sin(b), r * 1.3 * cos(b), i % 6 ? color : cyan, 3); } circle(0, 0, 80 + sin(a * 5) * 8, 8); glow(0, 0, 170, 0.65); break;
    }
    c.restore();
  }
  if (!mini) {
    const y = id === 0 ? 80 : 226;
    text("[ " + LABELS[kind].split("").join(" ") + " ]", y, 15, color);
    c.fillStyle = "#01061029"; for (let y = -H / 2; y < H / 2; y += 4) c.fillRect(-W / 2, y, W, 1);
  }
}

/**
 * One motion on a canvas. `start` is where in the loop it begins (0–1): Access Granted looks best from
 * its open lock, for example. With `still`, it draws that one frame only.
 */
export function Motion(props: { kind: MotionKind; mini?: boolean; still?: boolean; start?: number; className?: string; label?: string }) {
  const { kind, mini = false, still = false, start = 0 } = props;
  const ref = useRef<HTMLCanvasElement>(null);
  useEffect(() => {
    const canvas = ref.current;
    const context = canvas?.getContext("2d");
    if (!canvas || !context) return;
    const fit = () => {
      const ratio = Math.min(window.devicePixelRatio || 1, 2);
      const box = canvas.getBoundingClientRect();
      canvas.width = Math.max(1, Math.round(box.width * ratio));
      canvas.height = Math.max(1, Math.round(box.height * ratio));
    };
    fit();
    const begun = performance.now() - start * LOOP_MS;
    const frame = (now: number) => draw(context, kind, ((now - begun) % LOOP_MS) / LOOP_MS, mini);
    frame(performance.now());
    if (still) return;
    let raf = 0, last = 0;
    const loop = (now: number) => {
      raf = requestAnimationFrame(loop);
      if (document.hidden || now - last < 1000 / FPS) return;
      last = now;
      frame(now);
    };
    raf = requestAnimationFrame(loop);
    return () => cancelAnimationFrame(raf);
  }, [kind, mini, still, start]);
  return (
    <canvas
      ref={ref}
      className={`motion ${mini ? "motion-mini" : ""} ${props.className ?? ""}`.trim()}
      role={props.label ? "img" : undefined}
      aria-label={props.label}
      aria-hidden={props.label ? undefined : true}
    />
  );
}

/** Whether motions should stand still: the app's own setting or the system's. */
export function stillMotion(reducedSetting: boolean) {
  return reducedSetting || matchMedia("(prefers-reduced-motion: reduce)").matches;
}
