import { type KeyboardEvent, type MouseEvent, useEffect, useState } from "react";

const GLYPHS = "0123456789abcdef#$%&*+=<>/?";
/** How long the hidden words take to decode once tapped. */
export const REVEAL_MS = 450;
const STEP_MS = 30;

/** Text between `||` marks is hidden until tapped, as in Discord and Telegram. An unpaired `||` stays. */
export function splitSpoilers(text: string): { text: string; hidden: boolean }[] {
  const parts: { text: string; hidden: boolean }[] = [];
  const pattern = /\|\|([\s\S]+?)\|\|/g;
  let at = 0;
  for (const match of text.matchAll(pattern)) {
    if (match.index > at) parts.push({ text: text.slice(at, match.index), hidden: false });
    parts.push({ text: match[1]!, hidden: true });
    at = match.index + match[0].length;
  }
  if (at < text.length) parts.push({ text: text.slice(at), hidden: false });
  return parts;
}

/** For previews and anywhere a tap can't reveal: the hidden words become a bar. */
export function maskSpoilers(text: string): string {
  return splitSpoilers(text).map((part) => (part.hidden ? "▒▒▒▒" : part.text)).join("");
}

const noise = (length: number) =>
  Array.from({ length }, () => GLYPHS[Math.floor(Math.random() * GLYPHS.length)]).join("");

/** A message's text with its hidden parts. */
export function MessageText({ text, still }: { text: string; still: boolean }) {
  const parts = splitSpoilers(text);
  if (!parts.some((part) => part.hidden)) return <>{text}</>;
  return (
    <>
      {parts.map((part, index) => (part.hidden ? <Spoiler key={index} text={part.text} still={still} /> : part.text))}
    </>
  );
}

/**
 * Hidden words: shimmering cipher noise in the look's colours. A tap or Enter decodes them into the real
 * text with the look's reveal motion; with reduced motion they simply appear.
 */
export function Spoiler({ text, still }: { text: string; still: boolean }) {
  const [shown, setShown] = useState(false);
  const [ready, setReady] = useState(0);
  // The noise is made once, so it doesn't hint at the words by changing as they are typed.
  const [cover] = useState(() => noise(Math.min(Math.max(text.length, 3), 40)));

  useEffect(() => {
    if (!shown || ready >= text.length) return;
    if (still) return setReady(text.length);
    const step = Math.max(1, Math.ceil(text.length / (REVEAL_MS / STEP_MS)));
    const timer = setTimeout(() => setReady((done) => Math.min(text.length, done + step)), STEP_MS);
    return () => clearTimeout(timer);
  }, [shown, ready, text, still]);

  const reveal = (event: MouseEvent | KeyboardEvent) => {
    // A tap here only reveals: it doesn't open the message's menu or start a reply.
    event.stopPropagation();
    setShown(true);
  };

  if (shown) {
    const done = ready >= text.length;
    return (
      <span className={done ? "spoiler revealed" : "spoiler revealing"} aria-live="polite">
        {done ? text : text.slice(0, ready) + noise(text.length - ready)}
      </span>
    );
  }
  return (
    <span
      className="spoiler"
      role="button"
      tabIndex={0}
      aria-label="Hidden text, press to show"
      onClick={reveal}
      onPointerDown={(event) => event.stopPropagation()}
      onKeyDown={(event) => (event.key === "Enter" || event.key === " ") && (event.preventDefault(), reveal(event))}
    >
      <span aria-hidden="true">{cover}</span>
    </span>
  );
}
