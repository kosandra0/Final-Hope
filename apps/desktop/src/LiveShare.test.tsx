import { afterEach, expect, test, vi } from "vitest";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke }));
import { resetLive, startLive, stopLive } from "./live";

afterEach(() => {
  resetLive();
  invoke.mockReset();
});

test("starting sends a first update with the end time; Stop sends one that ends it", async () => {
  const fix = { latitude: 1, longitude: 2, accuracy_m: 5, taken_at_ms: 1000 };
  invoke.mockImplementation(async (command: string) => (command === "find_place" ? { ...fix, taken_at_ms: Date.now() } : undefined));
  await startLive("bob", 15 * 60_000);
  const first = invoke.mock.calls.find(([command]) => command === "send_place")![1].place;
  expect(first.live_first).toBe(true);
  expect(first.live_session).toMatch(/^[0-9a-f]{32}$/);
  expect(first.live_until_ms).toBeGreaterThan(Date.now() + 14 * 60_000);
  expect(JSON.parse(localStorage.getItem("fh-live-shares")!)).toHaveLength(1);
  invoke.mockClear();
  await stopLive("bob");
  const last = invoke.mock.calls.find(([command]) => command === "send_place")![1].place;
  expect(last.live_session).toBe(first.live_session);
  expect(last.live_until_ms).toBe(last.taken_at_ms);
  expect(last.live_first).toBe(false);
  expect(JSON.parse(localStorage.getItem("fh-live-shares")!)).toHaveLength(0);
});
