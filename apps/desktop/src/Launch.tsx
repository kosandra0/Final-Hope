import { useEffect, useState } from "react";
import { Motion } from "./Motion";

/** Shown once each time the app opens. */
export const LAUNCH_MS = 1600;
const SEEN = "fh-launch-shown";

/**
 * The Signal Breach motion over the app for a moment when it opens. Not with reduced motion, and only
 * once per run (a reload during the same run doesn't show it again). A tap or a key ends it early.
 */
export function Launch({ still }: { still: boolean }) {
  const [showing, setShowing] = useState(() => !still && sessionStorage.getItem(SEEN) === null);
  useEffect(() => {
    if (!showing) return;
    sessionStorage.setItem(SEEN, "1");
    const end = () => setShowing(false);
    const timer = setTimeout(end, LAUNCH_MS);
    window.addEventListener("keydown", end, { once: true });
    return () => {
      clearTimeout(timer);
      window.removeEventListener("keydown", end);
    };
  }, [showing]);
  if (!showing) return null;
  return (
    <div className="launch" aria-hidden="true" onPointerDown={() => setShowing(false)}>
      <Motion kind="breach" />
    </div>
  );
}
