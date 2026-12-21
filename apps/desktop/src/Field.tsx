import { useEffect, useRef } from "react";

const GLYPHS = "0123456789abcdef#$%&*+=<>/?";
const CELL = 18;
const FRAME_MS = 45;
const WAVE_MS = 2600;
const anyGlyph = () => GLYPHS[Math.floor(Math.random() * GLYPHS.length)]!;

const HOVER_MS = 350;

/** Cipher text behind every screen. Waves pass through it where it is touched, and behind the pointer. */
export function Field({ still = false, own = true }: { still?: boolean; own?: boolean }) {
  const canvas = useRef<HTMLCanvasElement>(null);
  useEffect(() => {
    const element = canvas.current!;
    const paint = element.getContext?.("2d");
    if (!paint) return;
    const quiet = still || matchMedia("(prefers-reduced-motion: reduce)").matches;
    let moved = 0;
    let glyphs: string[] = [];
    let columns = 0;
    let waves: { x: number; y: number; start: number; pointer?: number }[] = [];
    let last = 0;
    let frame = 0;
    let colours = ["#3ddc84", "#3ddc84"];
    // The glyphs at rest, drawn once: a frame copies this layer and draws only the glyphs a wave moves.
    // Redrawing all ~900 glyphs and reading the theme every frame halved scrolling speed on a Redmi 9A.
    const rest = document.createElement("canvas");
    const restPaint = rest.getContext?.("2d") ?? null;
    const font = '13px "Martian Mono", Consolas, monospace';
    const colour = (index: number) => colours[index % 5 === 0 ? 1 : 0]!;
    const at = (index: number) => [(index % columns) * CELL, Math.floor(index / columns) * CELL + CELL] as const;
    // The box a glyph is drawn in, with room for its descender but not its neighbours.
    const clearCell = (on: CanvasRenderingContext2D, x: number, y: number) => on.clearRect(x - 1, y - CELL + 2, CELL + 1, CELL + 2);
    const drawRest = () => {
      if (!restPaint) return;
      restPaint.clearRect(0, 0, rest.width, rest.height);
      restPaint.font = font;
      restPaint.globalAlpha = 0.18;
      glyphs.forEach((glyph, index) => {
        restPaint.fillStyle = colour(index);
        restPaint.fillText(glyph, ...at(index));
      });
    };
    const size = () => {
      element.width = element.clientWidth;
      element.height = element.clientHeight;
      rest.width = element.width;
      rest.height = element.height;
      columns = Math.ceil(element.width / CELL);
      glyphs = Array.from({ length: columns * Math.ceil(element.height / CELL) }, anyGlyph);
      const look = getComputedStyle(document.documentElement);
      colours = [look.getPropertyValue("--fh-field").trim() || "#3ddc84", look.getPropertyValue("--fh-field-2").trim() || "#3ddc84"];
      drawRest();
    };
    const draw = (now: number) => {
      paint.clearRect(0, 0, element.width, element.height);
      if (restPaint) paint.drawImage(rest, 0, 0);
      paint.font = font;
      const reach = Math.hypot(element.width, element.height);
      waves = waves.filter(({ start }) => now - start < WAVE_MS);
      glyphs.forEach((glyph, index) => {
        const [restX, restY] = at(index);
        let x = restX;
        let y = restY;
        let light = 0;
        for (const wave of waves) {
          const age = (now - wave.start) / WAVE_MS;
          const away = Math.hypot(restX - wave.x, restY - wave.y) || 1;
          const gap = age * reach - away;
          if (gap < 0 || gap > 90) continue;
          const force = (1 - gap / 90) * (1 - age);
          light = Math.max(light, force);
          x += ((restX - wave.x) / away) * force * 12;
          y += ((restY - wave.y) / away) * force * 12;
          if (Math.random() < 0.3) glyph = glyphs[index] = anyGlyph();
        }
        if (!restPaint) light = Math.max(light, 0.18);
        else if (light === 0) return;
        else {
          // Out of the resting layer while it moves, and back in with its new glyph.
          clearCell(paint, restX, restY);
          clearCell(restPaint, restX, restY);
          restPaint.globalAlpha = 0.18;
          restPaint.fillStyle = colour(index);
          restPaint.fillText(glyph, restX, restY);
        }
        paint.globalAlpha = Math.max(light, 0.18);
        paint.fillStyle = colour(index);
        paint.fillText(glyph, x, y);
      });
    };
    const loop = (now: number) => {
      frame = requestAnimationFrame(loop);
      if (document.hidden || now - last < FRAME_MS || (waves.length === 0 && last > 0)) return;
      last = now;
      draw(now);
    };
    const wave = (x: number, y: number, pointer?: number) => {
      waves = [...waves.slice(-3), { x, y, start: performance.now(), pointer }];
    };
    const touch = (event: PointerEvent) => wave(event.clientX, event.clientY, event.pointerId);
    // A touch that becomes a scroll is cancelled by the browser: waves answer taps, not scrolling.
    const cancel = (event: PointerEvent) => {
      if (!waves.some(({ pointer }) => pointer === event.pointerId)) return;
      waves = waves.filter(({ pointer }) => pointer !== event.pointerId);
      draw(performance.now());
    };
    const restart = () => {
      size();
      draw(performance.now());
    };
    const recolour = new MutationObserver(restart);
    recolour.observe(document.documentElement, { attributes: true, attributeFilter: ["data-theme"] });
    restart();
    addEventListener("resize", restart);
    if (quiet)
      return () => {
        recolour.disconnect();
        removeEventListener("resize", restart);
      };
    // Only the first screen has waves of its own. Elsewhere nothing is drawn while nobody does anything.
    const timer = own ? setInterval(() => wave(Math.random() * element.width, element.height * 0.9), 4000) : undefined;
    const follow = (event: PointerEvent) => {
      const now = performance.now();
      if (event.pointerType !== "mouse" || now - moved < HOVER_MS) return;
      moved = now;
      touch(event);
    };
    wave(element.width / 2, element.height * 0.9);
    frame = requestAnimationFrame(loop);
    addEventListener("pointerdown", touch);
    addEventListener("pointercancel", cancel);
    addEventListener("pointermove", follow);
    return () => {
      recolour.disconnect();
      clearInterval(timer);
      removeEventListener("pointercancel", cancel);
      cancelAnimationFrame(frame);
      removeEventListener("resize", restart);
      removeEventListener("pointerdown", touch);
      removeEventListener("pointermove", follow);
    };
  }, [still, own]);
  return <canvas ref={canvas} className="field" aria-hidden="true" />;
}
