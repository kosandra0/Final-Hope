import { act, cleanup, fireEvent, render } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { Launch, LAUNCH_MS } from "./Launch";
import { MOMENT_MS, useMoment } from "./Messages";
import { draw, type MotionKind } from "./Motion";

beforeEach(() => {
  vi.useFakeTimers();
  sessionStorage.clear();
});
afterEach(() => {
  cleanup();
  vi.useRealTimers();
});

test("the launch motion shows once per run and ends by itself", () => {
  const { container, unmount } = render(<Launch still={false} />);
  expect(container.querySelector(".launch")).not.toBeNull();
  act(() => vi.advanceTimersByTime(LAUNCH_MS));
  expect(container.querySelector(".launch")).toBeNull();
  unmount();
  expect(render(<Launch still={false} />).container.querySelector(".launch")).toBeNull();
});

test("a tap ends the launch motion, and reduced motion never shows it", () => {
  const { container } = render(<Launch still={false} />);
  fireEvent.pointerDown(container.querySelector(".launch")!);
  expect(container.querySelector(".launch")).toBeNull();
  cleanup();
  sessionStorage.clear();
  expect(render(<Launch still />).container.querySelector(".launch")).toBeNull();
});

function Chat({ verified, linked }: { verified: boolean; linked: boolean }) {
  return <p>{useMoment(verified, linked) ?? "calm"}</p>;
}

test("verifying and losing the link each show a short motion, opening a chat shows none", () => {
  const { container, rerender } = render(<Chat verified={false} linked />);
  expect(container.textContent).toBe("calm");
  rerender(<Chat verified linked />);
  expect(container.textContent).toBe("granted");
  // A later change that needs no motion doesn't keep this one on screen.
  rerender(<Chat verified linked={false} />);
  expect(container.textContent).toBe("error");
  act(() => vi.advanceTimersByTime(MOMENT_MS));
  expect(container.textContent).toBe("calm");
  rerender(<Chat verified={false} linked={false} />);
  expect(container.textContent).toBe("calm");
});

test("every motion draws, small and full size", () => {
  // jsdom has no canvas, so this records the calls instead.
  const context = new Proxy({ canvas: { width: 400, height: 212 } } as Record<string | symbol, unknown>, {
    get: (target, key) =>
      key in target ? target[key] : key === "createRadialGradient" ? () => ({ addColorStop() {} }) : () => undefined,
    set: (target, key, value) => ((target[key] = value), true),
  }) as unknown as CanvasRenderingContext2D;
  const kinds: MotionKind[] = ["breach", "relay", "error", "ghost", "stream", "phase", "loss", "mesh", "granted", "overload"];
  for (const kind of kinds) for (const mini of [true, false]) expect(() => draw(context, kind, 0.37, mini)).not.toThrow();
});
