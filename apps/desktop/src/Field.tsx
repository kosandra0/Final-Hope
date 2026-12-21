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
    let waves: { x: number; y: number; start: number }[] = [];
    let last = 0;
    let frame = 0;
    const size = () => {
      element.width = element.clientWidth;
      element.height = element.clientHeight;
      columns = Math.ceil(element.width / CELL);
      glyphs = Array.from({ length: columns * Math.ceil(element.height / CELL) }, anyGlyph);
    };
    const draw = (now: number) => {
      paint.clearRect(0, 0, element.width, element.height);
      paint.font = '13px "Martian Mono", Consolas, monospace';
      const look = getComputedStyle(document.documentElement);
      const colours = [look.getPropertyValue("--fh-field").trim() || "#3ddc84", look.getPropertyValue("--fh-field-2").trim() || "#3ddc84"];
      const reach = Math.hypot(element.width, element.height);
      waves = waves.filter(({ start }) => now - start < WAVE_MS);
      glyphs.forEach((glyph, index) => {
        let x = (index % columns) * CELL;
        let y = Math.floor(index / columns) * CELL + CELL;
        let light = 0.18;
        for (const wave of waves) {
          const age = (now - wave.start) / WAVE_MS;
          const away = Math.hypot(x - wave.x, y - wave.y) || 1;
          const gap = age * reach - away;
          if (gap < 0 || gap > 90) continue;
          const force = (1 - gap / 90) * (1 - age);
          light = Math.max(light, force);
          x += ((x - wave.x) / away) * force * 12;
          y += ((y - wave.y) / away) * force * 12;
          if (Math.random() < 0.3) glyphs[index] = anyGlyph();
        }
        paint.globalAlpha = light;
        paint.fillStyle = colours[index % 5 === 0 ? 1 : 0]!;
        paint.fillText(glyph, x, y);
      });
    };
    const loop = (now: number) => {
      frame = requestAnimationFrame(loop);
      if (document.hidden || now - last < FRAME_MS || (waves.length === 0 && last > 0)) return;
      last = now;
      draw(now);
    };
    const wave = (x: number, y: number) => {
      waves = [...waves.slice(-3), { x, y, start: performance.now() }];
    };
    const touch = (event: PointerEvent) => wave(event.clientX, event.clientY);
    const restart = () => {
      size();
      draw(performance.now());
    };
    restart();
    addEventListener("resize", restart);
    if (quiet) return () => removeEventListener("resize", restart);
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
    addEventListener("pointermove", follow);
    return () => {
      clearInterval(timer);
      cancelAnimationFrame(frame);
      removeEventListener("resize", restart);
      removeEventListener("pointerdown", touch);
      removeEventListener("pointermove", follow);
    };
  }, [still, own]);
  return <canvas ref={canvas} className="field" aria-hidden="true" />;
}
