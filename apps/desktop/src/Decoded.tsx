import { useEffect, useState } from "react";

const GLYPHS = "0123456789abcdef#$%&*+=<>/?";
const STEP_MS = 35;

/** A title that decodes from noise when it appears. Screen readers get the real text at once. */
export function Decoded({ text, still }: { text: string; still: boolean }) {
  const [ready, setReady] = useState(still ? text.length : 0);
  useEffect(() => {
    if (ready >= text.length) return;
    const timer = setTimeout(() => setReady(ready + 1), STEP_MS);
    return () => clearTimeout(timer);
  }, [ready, text]);
  const noise = [...text.slice(ready)].map(() => GLYPHS[Math.floor(Math.random() * GLYPHS.length)]).join("");
  return <h1 className="glitch" aria-label={text} data-text={text}>{text.slice(0, ready) + noise}</h1>;
}
