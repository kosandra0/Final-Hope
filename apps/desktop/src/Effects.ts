import { useEffect, useRef, useState } from "react";

/** How long a new message glitches (the CSS animation is as long). */
export const FRESH_MS = 1000;
/** How long the screen keeps its scroll glitch after the last scroll. */
export const SCROLL_MS = 260;

/**
 * Keys that just came in at the end of the list, for FRESH_MS. Nothing on the first render once `ready`,
 * and nothing for older items shown above, so opening a chat or loading history stays calm.
 */
export function useFresh(keys: string[], ready = true): ReadonlySet<string> {
  const known = useRef<Set<string>>(null);
  const last = useRef<string>(undefined);
  const [fresh, setFresh] = useState<ReadonlySet<string>>(new Set());
  // Each glitch ends on its own timer, even if more messages come meanwhile.
  const timers = useRef(new Set<ReturnType<typeof setTimeout>>());
  useEffect(() => {
    const running = timers.current;
    return () => running.forEach(clearTimeout);
  }, []);
  const joined = keys.join("\n");

  useEffect(() => {
    // Until the list has loaded once, what shows up is history, not news.
    if (!ready) return;
    const before = known.current;
    known.current = new Set(keys);
    const previousLast = last.current;
    last.current = keys.at(-1);
    if (!before) return;
    const from = previousLast === undefined ? 0 : keys.indexOf(previousLast) + 1;
    const added = keys.slice(from).filter((key) => !before.has(key));
    if (added.length === 0) return;
    setFresh((now) => new Set([...now, ...added]));
    const timer = setTimeout(() => {
      timers.current.delete(timer);
      setFresh((now) => new Set([...now].filter((key) => !added.includes(key))));
    }, FRESH_MS);
    timers.current.add(timer);
    // `joined` stands for `keys`.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [joined, ready]);

  return fresh;
}

/** While anything scrolls, the page carries `data-scrolling` and the CSS adds a light glitch. */
export function useScrollGlitch(still: boolean) {
  useEffect(() => {
    if (still) return;
    const root = document.documentElement;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const onScroll = () => {
      // Set once per scroll: each change restyles the page.
      if (root.dataset.scrolling !== "true") root.dataset.scrolling = "true";
      clearTimeout(timer);
      timer = setTimeout(() => delete root.dataset.scrolling, SCROLL_MS);
    };
    document.addEventListener("scroll", onScroll, { capture: true, passive: true });
    return () => {
      document.removeEventListener("scroll", onScroll, { capture: true });
      clearTimeout(timer);
      delete root.dataset.scrolling;
    };
  }, [still]);
}
