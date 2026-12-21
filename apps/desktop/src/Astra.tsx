import { type RefObject, useEffect, useLayoutEffect, useRef, useState } from "react";
import type { ThemeId } from "./Theme";

/** The Astra scene behind each look. */
export const SCENES: Record<ThemeId, string> = {
  signal: "signal-net",
  aqua: "aqua-drift",
  glitch: "glitch-protocol",
  error: "critical-error",
  hacker: "hacker-terminal",
  vault: "cryptographic-vault",
  intercept: "packet-interceptor",
  firewall: "firewall-defense",
};

type Engine = import("./astra/engine").Engine;
const PHONE_SIGNAL_PIXELS = 100_000;

/** The look the app shows now (Theme.tsx sets it on the page). */
function currentLook(): ThemeId {
  const look = document.documentElement.dataset.theme as ThemeId | undefined;
  return look && look in SCENES ? look : "signal";
}

/** Whether this device can draw the scenes. Old phones without WebGL 2 keep the plain look. */
function canDraw() {
  return typeof ResizeObserver === "function" && typeof IntersectionObserver === "function" && "WebGL2RenderingContext" in window;
}

/**
 * Draws an Astra scene into `canvas`, at a low frame rate and size to spare old phones. It stops
 * when the app is hidden; with reduced motion it shows one still frame.
 */
function useScene(
  root: RefObject<HTMLElement | null>,
  canvas: RefObject<HTMLCanvasElement | null>,
  options: { scene: (look: ThemeId) => string; still: boolean; intensity: number; maxPixels: number },
) {
  const engine = useRef<Engine>(null);
  const { still, intensity, maxPixels } = options;
  const scene = useRef(options.scene);
  scene.current = options.scene;

  useLayoutEffect(() => {
    if (!root.current || !canvas.current || !canDraw()) return;
    let made: Engine | undefined;
    let stopped = false;
    // The engine is loaded only where it is drawn.
    void Promise.all([import("./astra/engine"), import("./astra/cyber")]).then(([{ createEngine, registry }, { CYBER_SCENES }]) => {
      if (stopped || !root.current || !canvas.current) return;
      for (const scene of CYBER_SCENES) registry[scene.id] ??= { ...scene, number: "00" };
      made = createEngine(root.current, canvas.current, {
        initial: scene.current(currentLook()),
        storageKey: null,
        maxPixels,
        fps: 30,
      });
      engine.current = made;
    });
    // Follow the look when it changes in Settings.
    const watcher = new MutationObserver(() => engine.current?.setTheme(scene.current(currentLook())));
    watcher.observe(document.documentElement, { attributes: true, attributeFilter: ["data-theme"] });
    return () => {
      stopped = true;
      watcher.disconnect();
      made?.destroy();
      engine.current = null;
    };
  }, [root, canvas, maxPixels]);

  useEffect(() => {
    const root = document.documentElement;
    const apply = () => {
      const now = engine.current;
      if (!now) return false;
      // Drawing while the page scrolls halved the frame rate on a Redmi 9A (e2e/lag.e2e.mjs), so the
      // scene holds its frame during a scroll and goes on right after (Effects.ts, SCROLL_MS).
      now.configure({ intensity, playing: !still && root.dataset.scrolling !== "true" });
      if (still) now.seek(0.3);
      return true;
    };
    const scrolling = new MutationObserver(() => apply());
    scrolling.observe(root, { attributes: true, attributeFilter: ["data-scrolling"] });
    if (apply()) return () => scrolling.disconnect();
    // Right after start the engine may still be loading.
    const timer = setInterval(() => apply() && clearInterval(timer), 100);
    return () => {
      clearInterval(timer);
      scrolling.disconnect();
    };
  }, [still, intensity]);
}

/** The look's moving scene behind every screen. */
export function Backdrop({ still }: { still: boolean }) {
  const root = useRef<HTMLDivElement>(null);
  const canvas = useRef<HTMLCanvasElement>(null);
  // Phones draw fewer pixels: their screens are small, and their batteries matter more. Signal's
  // scene costs the most: at 250k pixels a Redmi 9A showed the dashboard at 22 fps (e2e/lag.e2e.mjs).
  // The engine takes its size when it starts, so it starts again when the budget changes.
  const [look, setLook] = useState(currentLook);
  useEffect(() => {
    const watcher = new MutationObserver(() => setLook(currentLook()));
    watcher.observe(document.documentElement, { attributes: true, attributeFilter: ["data-theme"] });
    return () => watcher.disconnect();
  }, []);
  const phone = matchMedia("(pointer: coarse)").matches;
  const pixels = phone ? (look === "signal" ? PHONE_SIGNAL_PIXELS : 250_000) : 600_000;
  useScene(root, canvas, { scene: (look) => SCENES[look], still, intensity: 0.55, maxPixels: pixels });
  return (
    <div className="backdrop" ref={root} aria-hidden="true">
      <canvas ref={canvas} />
    </div>
  );
}

/** A real radar sweep behind the dashboard's map of who is connected. */
export function Scope({ still }: { still: boolean }) {
  const root = useRef<HTMLDivElement>(null);
  const canvas = useRef<HTMLCanvasElement>(null);
  useScene(root, canvas, { scene: () => "recon-scope", still, intensity: 1, maxPixels: 160_000 });
  return (
    <div className="scope" ref={root} aria-hidden="true">
      <canvas ref={canvas} />
    </div>
  );
}
