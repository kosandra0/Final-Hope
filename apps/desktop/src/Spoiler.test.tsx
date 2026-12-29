import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { MessageText, maskSpoilers, splitSpoilers } from "./Spoiler";

beforeEach(() => vi.useFakeTimers());
afterEach(() => {
  cleanup();
  vi.useRealTimers();
});

test("text between || marks is hidden; unpaired or empty marks stay as written", () => {
  expect(splitSpoilers("a ||b|| c")).toEqual([
    { text: "a ", hidden: false },
    { text: "b", hidden: true },
    { text: " c", hidden: false },
  ]);
  expect(splitSpoilers("one || only")).toEqual([{ text: "one || only", hidden: false }]);
  expect(splitSpoilers("||||")).toEqual([{ text: "||||", hidden: false }]);
  expect(maskSpoilers("pin ||4821||")).toBe("pin ▒▒▒▒");
});

test("hidden words are not on screen until pressed, then they decode", () => {
  const { container } = render(<p><MessageText text="the pin is ||4821||" still={false} /></p>);
  expect(container.textContent).not.toContain("4821");
  fireEvent.click(screen.getByRole("button", { name: "Hidden text, press to show" }));
  // Each decoding step comes after the last one has shown.
  for (let step = 0; step < 40; step++) act(() => vi.advanceTimersByTime(30));
  expect(container.textContent).toBe("the pin is 4821");
  expect(screen.queryByRole("button")).toBeNull();
});

test("Enter reveals too, and with reduced motion the words appear at once", () => {
  const { container } = render(<p><MessageText text="||secret||" still /></p>);
  fireEvent.keyDown(screen.getByRole("button"), { key: "Enter" });
  act(() => vi.advanceTimersByTime(0));
  expect(container.textContent).toBe("secret");
});

test("a press on hidden words doesn't reach the message around it", () => {
  const outer = vi.fn();
  render(<p onClick={outer}><MessageText text="||x||" still /></p>);
  fireEvent.click(screen.getByRole("button"));
  expect(outer).not.toHaveBeenCalled();
});
