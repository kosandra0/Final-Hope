import { useEffect, useRef, useState } from "react";
import type { Snapshot } from "./api";

/** A line of real values in the style of a terminal. It repeats what the screens say, so it is decoration. */
export function Hud({ snapshot }: { snapshot: Snapshot }) {
  const [now, setNow] = useState(() => new Date());
  useEffect(() => {
    const timer = setInterval(() => setNow(new Date()), 1000);
    return () => clearInterval(timer);
  }, []);
  const links = snapshot.nearby.length;
  const before = useRef(links);
  const [pulse, setPulse] = useState(0);
  useEffect(() => {
    if (links !== before.current) setPulse((count) => count + 1);
    before.current = links;
  }, [links]);
  const net = [snapshot.lan === "on" && "WIFI", snapshot.bluetooth === "on" && "BLE", snapshot.internet === "on" && "WAN"].filter(Boolean);
  return (
    <p className="hud mono" aria-hidden="true">
      <span key={pulse} className={pulse ? "pulse" : undefined}>LINK {String(links).padStart(2, "0")}</span>
      <span>NET {net.join("+") || "--"}</span>
      <span>QUEUE {String(snapshot.waiting).padStart(2, "0")}</span>
      <span className="clock">{now.toLocaleTimeString([], { hour12: false })}</span>
    </p>
  );
}

const FIRST_MS = 6000;
const SPREAD_MS = 14000;

/** Now and then the picture tears for a moment, as with a bad signal. Never while someone types. */
export function useTearing(still: boolean) {
  useEffect(() => {
    if (still) return;
    let timer: ReturnType<typeof setTimeout>;
    const root = document.documentElement;
    const tear = () => {
      const typing = document.activeElement?.matches("input, textarea") ?? false;
      if (!typing && !document.hidden) {
        root.dataset.tear = "true";
        setTimeout(() => delete root.dataset.tear, 420);
      }
      timer = setTimeout(tear, FIRST_MS + Math.random() * SPREAD_MS);
    };
    timer = setTimeout(tear, FIRST_MS);
    return () => {
      clearTimeout(timer);
      delete root.dataset.tear;
    };
  }, [still]);
}
