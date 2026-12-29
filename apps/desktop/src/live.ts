import { useEffect, useSyncExternalStore } from "react";
import { api, type Place } from "./api";

/** One live location this device shares. Kept in the app's storage so it goes on after a restart. */
export type LiveShare = { contact: string; session: string; until_ms: number };

const KEY = "fh-live-shares";
/** How often a new position is sent while sharing. */
export const LIVE_EVERY_MS = 60_000;
export const DURATIONS = [
  { label: "15 minutes", ms: 15 * 60_000 },
  { label: "1 hour", ms: 60 * 60_000 },
  { label: "8 hours", ms: 8 * 60 * 60_000 },
] as const;

let shares: LiveShare[] = read();
const listeners = new Set<() => void>();

function read(): LiveShare[] {
  try {
    const list = JSON.parse(localStorage.getItem(KEY) ?? "[]") as LiveShare[];
    return Array.isArray(list) ? list.filter((share) => share.until_ms > Date.now()) : [];
  } catch {
    return [];
  }
}

function save(next: LiveShare[]) {
  shares = next;
  try {
    localStorage.setItem(KEY, JSON.stringify(next));
  } catch {
    // Without storage it still works until the app closes.
  }
  listeners.forEach((listener) => listener());
}

function newSession(): string {
  const bytes = crypto.getRandomValues(new Uint8Array(16));
  return [...bytes].map((byte) => byte.toString(16).padStart(2, "0")).join("");
}

/** Sends one position of a share. `ending` tells the other side it is over. */
async function sendUpdate(share: LiveShare, ending = false, first = false) {
  const found = await api.findPlace();
  const place: Place = {
    ...found,
    live_session: share.session,
    live_until_ms: ending ? found.taken_at_ms : share.until_ms,
    live_first: first,
  };
  await api.sendPlace(share.contact, place);
}

/** Starts sharing with one contact (replacing an earlier share with them) and sends the first position. */
export async function startLive(contact: string, durationMs: number) {
  const share = { contact, session: newSession(), until_ms: Date.now() + durationMs };
  await sendUpdate(share, false, true);
  save([...shares.filter((one) => one.contact !== contact), share]);
}

/** Stops sharing now. The last position says so. */
export async function stopLive(contact: string) {
  const share = shares.find((one) => one.contact === contact);
  save(shares.filter((one) => one.contact !== contact));
  if (share) await sendUpdate(share, true).catch(() => {});
}

export function useLiveShares(): LiveShare[] {
  return useSyncExternalStore(
    (listener) => (listeners.add(listener), () => void listeners.delete(listener)),
    () => shares,
  );
}

/** Runs in the app shell: a new position every LIVE_EVERY_MS for each share, until it ends. */
export function useLiveRunner() {
  useEffect(() => {
    const tick = () => {
      const now = Date.now();
      const ended = shares.filter((share) => share.until_ms <= now);
      if (ended.length) save(shares.filter((share) => share.until_ms > now));
      for (const share of shares) void sendUpdate(share).catch(() => {});
    };
    const timer = setInterval(tick, LIVE_EVERY_MS);
    return () => clearInterval(timer);
  }, []);
}

/** For tests: forget every share. */
export function resetLive() {
  save([]);
}
