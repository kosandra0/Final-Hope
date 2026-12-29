import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import type { Message, Place } from "./api";
import { collapseLive, isLive, LivePlaceNote } from "./Location";

afterEach(cleanup);

const place = (latitude: number, taken: number, until?: number, session = "s1"): Place => ({
  latitude,
  longitude: 77.5,
  accuracy_m: 9,
  taken_at_ms: taken,
  live_session: until === undefined ? null : session,
  live_until_ms: until ?? null,
});
const message = (id: string, p: Place | null, text = ""): Message => ({
  id, outgoing: false, text, created_at_ms: 0, state: "delivered", alert: null, place: p, file: null,
});

test("a live location shows once, where it started, with the newest position", () => {
  const list = [
    message("1", place(12.0, 1000, 9e12)),
    message("2", null, "hello"),
    message("3", place(12.5, 61000, 9e12)),
    message("4", place(30, 5, undefined)),
  ];
  const shown = collapseLive(list);
  expect(shown.map((m) => m.id)).toEqual(["1", "2", "4"]);
  expect(shown[0]!.place!.latitude).toBe(12.5);
});

test("it is live until its time, and an ending update or the time running out ends it", () => {
  expect(isLive(place(1, 1000, 5000), 2000)).toBe(true);
  expect(isLive(place(1, 1000, 5000), 6000)).toBe(false);
  expect(isLive(place(1, 4000, 4000), 2000)).toBe(false);
});

test("the sender can stop it from the card; the other person can't", () => {
  const stop = vi.fn();
  render(<LivePlaceNote place={place(12, Date.now(), Date.now() + 60_000)} own onStop={stop} />);
  expect(screen.getByText("Your live location")).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Stop sharing" }));
  expect(stop).toHaveBeenCalled();
  cleanup();
  render(<LivePlaceNote place={place(12, Date.now(), Date.now() + 60_000)} own={false} onStop={stop} />);
  expect(screen.queryByRole("button", { name: "Stop sharing" })).toBeNull();
  cleanup();
  render(<LivePlaceNote place={place(12, 1000, 1000)} own={false} />);
  expect(screen.getByText(/Ended/)).toBeTruthy();
});
