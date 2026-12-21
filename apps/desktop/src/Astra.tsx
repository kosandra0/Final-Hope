import { type RefObject, useEffect, useLayoutEffect, useRef } from "react";
import type { ThemeId } from "./Theme";

/** The Astra scene behind each look. */
export const SCENES: Record<ThemeId, string> = {
  signal: "signal-net",
  aqua: "aqua-drift",
  glitch: "glitch-protocol",
  error: "critical-error",
  hacker: "hacker-terminal",
};

type Engine = import("./astra/engine").Engine;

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
    void import("./astra/engine").then(({ createEngine }) => {
      if (stopped || !root.current || !canvas.current) return;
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
    const apply = () => {
      const now = engine.current;
      if (!now) return false;
      now.configure({ intensity, playing: !still });
      if (still) now.seek(0.3);
      return true;
    };
    if (apply()) return;
    // Right after start the engine may still be loading.
    const timer = setInterval(() => apply() && clearInterval(timer), 100);
    return () => clearInterval(timer);
  }, [still, intensity]);
}

/** The look's moving scene behind every screen. */
export function Backdrop({ still }: { still: boolean }) {
  const root = useRef<HTMLDivElement>(null);
  const canvas = useRef<HTMLCanvasElement>(null);
  // Phones draw fewer pixels: their screens are small, and their batteries matter more.
  const pixels = matchMedia("(pointer: coarse)").matches ? 250_000 : 600_000;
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
