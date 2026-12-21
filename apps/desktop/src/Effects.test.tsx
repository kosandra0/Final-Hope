import { act, cleanup, fireEvent, render } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { FRESH_MS, SCROLL_MS, useFresh, useScrollGlitch } from "./Effects";

beforeEach(() => vi.useFakeTimers());
afterEach(() => {
  cleanup();
  vi.useRealTimers();
});

function List({ keys, ready = true }: { keys: string[]; ready?: boolean }) {
  const fresh = useFresh(keys, ready);
  return (
    <ol>
      {keys.map((key) => (
        <li key={key} className={fresh.has(key) ? "fresh" : undefined}>{key}</li>
      ))}
    </ol>
  );
}

const freshOnes = (container: HTMLElement) => [...container.querySelectorAll(".fresh")].map((li) => li.textContent);

test("only messages that come in at the end glitch, and only for a moment", () => {
  const { container, rerender } = render(<List keys={["a", "b"]} />);
  expect(freshOnes(container)).toEqual([]);
  rerender(<List keys={["a", "b", "c"]} />);
  expect(freshOnes(container)).toEqual(["c"]);
  // Older messages shown above don't glitch.
  rerender(<List keys={["x", "a", "b", "c"]} />);
  expect(freshOnes(container)).toEqual(["c"]);
  act(() => vi.advanceTimersByTime(FRESH_MS));
  expect(freshOnes(container)).toEqual([]);
});

test("a first message in an empty chat glitches too", () => {
  const { container, rerender } = render(<List keys={[]} />);
  rerender(<List keys={["a"]} />);
  expect(freshOnes(container)).toEqual(["a"]);
});

test("history that is still loading doesn't count as new", () => {
  const { container, rerender } = render(<List keys={[]} ready={false} />);
  rerender(<List keys={["a", "b", "c"]} />);
  expect(freshOnes(container)).toEqual([]);
  rerender(<List keys={["a", "b", "c", "d"]} />);
  expect(freshOnes(container)).toEqual(["d"]);
});

function Scrolling({ still }: { still: boolean }) {
  useScrollGlitch(still);
  return <div data-testid="pane" style={{ overflow: "auto" }} />;
}

test("scrolling glitches the screen lightly until it stops, unless motion is reduced", () => {
  const { getByTestId, rerender } = render(<Scrolling still={false} />);
  const root = document.documentElement;
  fireEvent.scroll(getByTestId("pane"));
  expect(root.dataset.scrolling).toBe("true");
  act(() => vi.advanceTimersByTime(SCROLL_MS));
  expect(root.dataset.scrolling).toBeUndefined();
  rerender(<Scrolling still />);
  fireEvent.scroll(getByTestId("pane"));
  expect(root.dataset.scrolling).toBeUndefined();
});
