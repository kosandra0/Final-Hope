import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke }));
import { ForceUpdate, isNewer, notesFor, PENDING } from "./ForceUpdate";

const file = { name: "FINAL-HOPE_1.8.0_x64-setup.exe", url: "https://github.com/x", size: 10, sha256: "a".repeat(64) };
const newer = { version: "1.8.0", newer: true, page: "", file, notes: "- New: both\n- [Android] New: phone only\n- [Windows] Fixed: pc only\n" };

beforeEach(() => localStorage.clear());
afterEach(() => {
  cleanup();
  invoke.mockReset();
});

test("versions compare by number", () => {
  expect(isNewer("1.10.0", "1.9.9")).toBe(true);
  expect(isNewer("1.7.0", "1.7.0")).toBe(false);
  expect(isNewer("1.8", "1.7.0")).toBe(false);
});

test("a newer version shows a window that Escape doesn't close; Install starts the checked install", async () => {
  invoke.mockImplementation(async (command: string) => (command === "check_update" ? newer : undefined));
  render(<ForceUpdate version="1.7.0" />);
  const dialog = await screen.findByRole("alertdialog", { name: "Version 1.8.0 is here" });
  expect(screen.queryByRole("button", { name: /close|later|not now/i })).toBeNull();
  fireEvent.keyDown(window, { key: "Escape" });
  expect(dialog.isConnected).toBe(true);
  // The PC sees its own notes only.
  expect(screen.getByText("pc only")).toBeTruthy();
  expect(screen.queryByText("phone only")).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Install 1.8.0" }));
  await waitFor(() => expect(invoke).toHaveBeenCalledWith("install_update"));
});

test("it comes back at the next start even offline, and goes once the app is that version", async () => {
  localStorage.setItem(PENDING, JSON.stringify(newer));
  invoke.mockRejectedValue("update_unavailable");
  const first = render(<ForceUpdate version="1.7.0" />);
  expect(screen.getByRole("alertdialog")).toBeTruthy();
  first.unmount();
  render(<ForceUpdate version="1.8.0" />);
  expect(screen.queryByRole("alertdialog")).toBeNull();
  expect(localStorage.getItem(PENDING)).toBeNull();
});

test("no window when GitHub has nothing newer, or can't be reached", async () => {
  invoke.mockResolvedValue({ ...newer, version: "1.7.0", newer: false });
  render(<ForceUpdate version="1.7.0" />);
  await waitFor(() => expect(invoke).toHaveBeenCalled());
  expect(screen.queryByRole("alertdialog")).toBeNull();
});

test("the phone's notes leave out Windows-only lines", () => {
  expect(notesFor(newer, "android").map((c) => c.text)).toEqual(["both", "phone only"]);
});

test("emergency alerts stay possible: the window steps down to a bar with Install, never a close", async () => {
  invoke.mockImplementation(async (command: string) => (command === "check_update" ? newer : undefined));
  const open = vi.fn();
  const view = render(<ForceUpdate version="1.7.0" openEmergency={open} />);
  fireEvent.click(await screen.findByRole("button", { name: "Send an emergency alert first" }));
  expect(open).toHaveBeenCalled();
  view.rerender(<ForceUpdate version="1.7.0" emergency openEmergency={open} />);
  expect(screen.queryByRole("alertdialog")).toBeNull();
  const bar = screen.getByRole("region", { name: "New version" });
  expect(bar.textContent).toContain("1.8.0");
  expect(screen.getByRole("button", { name: "Install 1.8.0" })).toBeTruthy();
  expect(screen.queryByRole("button", { name: /close|later|not now/i })).toBeNull();
  view.rerender(<ForceUpdate version="1.7.0" openEmergency={open} />);
  expect(screen.getByRole("alertdialog")).toBeTruthy();
});
