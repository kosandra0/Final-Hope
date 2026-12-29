import { forPlatform, readChangelog } from "./UpdateLog";
import changelogText from "../../../CHANGELOG.md?raw";
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type { AlertNote, Conversation, Group, GroupMessage, Message, Session, Snapshot } from "./api";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke }));

/** The app's own "something changed" event, which tests can trigger. */
const events = vi.hoisted(() => ({ changed: () => {} }));
vi.mock("@tauri-apps/api/event", () => ({
  listen: async (_name: string, callback: () => void) => {
    events.changed = callback;
    return () => {};
  },
}));

import { App } from "./App";

const ready: Session = {
  state: "ready",
  profile: { username: "pibu", short_code: "AAAA-BBBB-CCCC-DDDD", created_at_ms: 1 },
};
const snapshot = (session: Session, reduced_motion = false, more: Partial<Snapshot> = {}): Snapshot => ({
  version: "1.2.0",
  session,
  reduced_motion,
  background: false,
  relay: false,
  shows_last_seen: true,
  auto_download: true,
  shows_typing: true,
  shows_seen: true,
  notification_detail: "none",
  findable_by_name: false,
  picture: 0,
  app_lock: null,
  app_lock_retry_at_ms: 0,
  keep_days: 0,
  waiting: 0,
  carried: 0,
  unread_alerts: 0,
  lan: "off",
  bluetooth: "off",
  internet: "off",
  code: "FH.own-code",
  expected: [],
  nearby: [],
  conversations: [],
  groups: [],
  ...more,
});
const bobby: Conversation = {
  id: "b0b",
  username: "bobby",
  short_code: "BBBB-1111-2222-3333",
  relationship: "added",
  verified: false,
  safety_number: "12345 67890",
  name_conflict: false,
  unread: 0,
  muted: false,
  picture: 0,
  last_text: null,
  last_alert: null,
  last_place: false,
  last_file: false,
  last_at_ms: null,
};

/** Answers each command; a thrown string stands for a backend error code. */
function backend(answers: Record<string, (args: Record<string, unknown>) => unknown>) {
  invoke.mockImplementation(async (command: string, args: Record<string, unknown>) => {
    const answer = answers[command];
    if (!answer) throw new Error(`unexpected command ${command}`);
    return answer(args);
  });
}

beforeEach(() => {
  invoke.mockReset();
});
afterEach(cleanup);

test("first start creates a profile and shows the dashboard", async () => {
  const create = vi.fn(() => snapshot(ready));
  backend({ load: () => snapshot({ state: "needs_profile" }), create_profile: create });
  render(<App />);
  await userEvent.type(await screen.findByLabelText("Username"), "Pibu");
  await userEvent.click(screen.getByRole("button", { name: "Create identity" }));
  expect(await screen.findByRole("heading", { name: "Dashboard" })).toBeTruthy();
  expect(create).toHaveBeenCalledWith({ username: "Pibu" });
  expect(screen.getByText("AAAA-BBBB-CCCC-DDDD")).toBeTruthy();
});

test("a refused name is explained and the person stays on the form", async () => {
  backend({
    load: () => snapshot({ state: "needs_profile" }),
    create_profile: () => {
      throw "username_reserved";
    },
  });
  render(<App />);
  await userEvent.type(await screen.findByLabelText("Username"), "admin");
  await userEvent.click(screen.getByRole("button", { name: "Create identity" }));
  expect(await screen.findByText("That name is reserved. Choose another one.")).toBeTruthy();
  expect(screen.getByLabelText("Username").getAttribute("aria-invalid")).toBe("true");
});

test("storage and key problems never offer a new identity", async () => {
  backend({
    load: () => {
      throw "storage_damaged";
    },
  });
  const { unmount } = render(<App />);
  expect((await screen.findByRole("alert")).textContent).toContain("damaged");
  expect(screen.queryByRole("button")).toBeNull();
  unmount();

  backend({ load: () => snapshot({ state: "identity_problem", problem: "key_missing" }) });
  render(<App />);
  expect((await screen.findByRole("alert")).textContent).toContain("missing");
  expect(screen.queryByRole("button")).toBeNull();
});

test("no connection is claimed", async () => {
  backend({ load: () => snapshot(ready) });
  render(<App />);
  expect(await screen.findAllByText("Off")).toHaveLength(3);
  expect(screen.getByText("Not searching")).toBeTruthy();
  expect(screen.getAllByText("Off")[0]).toBeTruthy();
  expect(screen.queryByText(/connected|online|delivered/i)).toBeNull();
});

test("console shows replies as plain text and can be cleared", async () => {
  const replies: Record<string, unknown> = {
    help: { kind: "text", text: "<b>commands</b>" },
    dir: { kind: "rejected", text: "Unknown command." },
    clear: { kind: "clear" },
  };
  backend({ load: () => snapshot(ready), run_console: ({ input }) => replies[input as string] });
  render(<App />);
  await userEvent.click(await screen.findByRole("button", { name: "Console" }));
  const command = screen.getByLabelText("Command");
  await userEvent.type(command, "help{Enter}");
  expect(await screen.findByText("<b>commands</b>")).toBeTruthy();
  await userEvent.type(command, "dir{Enter}");
  expect(await screen.findByText("Unknown command.")).toBeTruthy();
  await userEvent.type(command, "clear{Enter}");
  expect(screen.getByRole("log").textContent).toBe("");
});

test("settings rename and reduce motion", async () => {
  const renamed: Session = { ...ready, profile: { ...ready.profile, username: "new_name" } };
  backend({
    load: () => snapshot(ready),
    rename: () => snapshot(renamed),
    set_reduced_motion: ({ enabled }) => snapshot(renamed, enabled as boolean),
  });
  render(<App />);
  await userEvent.click(await screen.findByRole("button", { name: "Settings" }));
  const name = screen.getByLabelText("Username") as HTMLInputElement;
  await userEvent.clear(name);
  await userEvent.type(name, "New_Name");
  await userEvent.click(screen.getByRole("button", { name: "Save name" }));
  expect(await screen.findByText("Saved")).toBeTruthy();
  expect(name.value).toBe("new_name");
  await userEvent.click(screen.getByLabelText("Reduce motion"));
  expect((screen.getByLabelText("Reduce motion") as HTMLInputElement).checked).toBe(true);
  expect(document.documentElement.dataset.reducedMotion).toBe("true");
});

test("console survives browsers where scrollIntoView returns a promise", async () => {
  Element.prototype.scrollIntoView = (() => Promise.resolve()) as unknown as Element["scrollIntoView"];
  try {
    backend({ load: () => snapshot(ready), run_console: () => ({ kind: "text", text: "reply" }) });
    render(<App />);
    await userEvent.click(await screen.findByRole("button", { name: "Console" }));
    await userEvent.type(screen.getByLabelText("Command"), "help{Enter}");
    expect(await screen.findByText("reply")).toBeTruthy();
    await userEvent.click(screen.getByRole("button", { name: "Dashboard" }));
    expect(screen.getByRole("heading", { name: "Dashboard" })).toBeTruthy();
  } finally {
    Reflect.deleteProperty(Element.prototype, "scrollIntoView");
  }
});

test("local Wi-Fi is turned on by the person, and a nearby device can be added", async () => {
  const near = { id: bobby.id, username: "bobby", short_code: bobby.short_code, route: "lan" as const, typing: false, typing_in: null };
  const on = snapshot(ready, false, { lan: "on", nearby: [near] });
  const added = { ...on, conversations: [bobby] };
  const turnOn = vi.fn(() => on);
  backend({ load: () => snapshot(ready), set_lan: turnOn, add_contact: () => added, messages: () => [] });
  render(<App />);
  await userEvent.click(await screen.findByRole("button", { name: "Turn on local Wi-Fi" }));
  expect(turnOn).toHaveBeenCalledWith({ enabled: true });
  await userEvent.click(await screen.findByRole("button", { name: "Add bobby" }));
  expect(await screen.findByRole("region", { name: "Conversation with bobby" })).toBeTruthy();
});

test("a conversation shows text safely, honest states, and sends", async () => {
  const list: Message[] = [
    { id: "1", outgoing: false, text: "<img src=x onerror=alert(1)>", created_at_ms: 1, state: "delivered", alert: null, place: null, file: null },
    { id: "2", outgoing: true, text: "hello", created_at_ms: 2, state: "sent_to_peer", alert: null, place: null, file: null },
  ];
  const send = vi.fn(({ text }: Record<string, unknown>) => {
    list.push({ id: "3", outgoing: true, text: text as string, created_at_ms: 3, state: "queued", alert: null, place: null, file: null });
  });
  backend({
    load: () => snapshot(ready, false, { conversations: [{ ...bobby, unread: 1 }] }),
    messages: () => [...list],
    send_text: send,
  });
  render(<App />);
  await userEvent.click(await screen.findByRole("button", { name: /Messages/ }));
  await userEvent.click(screen.getByRole("button", { name: /bobby/ }));
  expect(await screen.findByText("<img src=x onerror=alert(1)>")).toBeTruthy();
  expect(document.querySelector("img:not(.logo)")).toBeNull();
  expect(screen.getByText(/Received by their device, not confirmed/)).toBeTruthy();
  expect(screen.queryByText(/Delivered/)).toBeNull();
  await userEvent.type(screen.getByLabelText("Message"), "new one");
  await userEvent.click(screen.getByRole("button", { name: "Send" }));
  expect(send).toHaveBeenCalledWith({ id: "b0b", text: "new one" });
  expect(await screen.findByText(/Waiting to connect/)).toBeTruthy();
  expect((screen.getByLabelText("Message") as HTMLTextAreaElement).value).toBe("");
  list[1]!.state = "delivered";
  events.changed();
  expect(await screen.findByText(/Delivered/)).toBeTruthy();
});

test("a failed send keeps what was typed", async () => {
  backend({
    load: () => snapshot(ready, false, { conversations: [bobby] }),
    messages: () => [],
    send_text: () => {
      throw "storage_unavailable";
    },
  });
  render(<App />);
  await userEvent.click(await screen.findByRole("button", { name: /Messages/ }));
  await userEvent.click(screen.getByRole("button", { name: /bobby/ }));
  await userEvent.type(screen.getByLabelText("Message"), "keep me");
  await userEvent.click(screen.getByRole("button", { name: "Send" }));
  expect((await screen.findByRole("alert")).textContent).toContain("could not be opened");
  expect((screen.getByLabelText("Message") as HTMLTextAreaElement).value).toBe("keep me");
});

test("requests must be accepted, and blocked people can't be written to", async () => {
  let relationship: Conversation["relationship"] = "request";
  const now = () => snapshot(ready, false, { conversations: [{ ...bobby, relationship, name_conflict: true }] });
  backend({
    load: now,
    messages: () => [],
    add_contact: () => ((relationship = "added"), now()),
    block_contact: () => ((relationship = "blocked"), now()),
  });
  render(<App />);
  await userEvent.click(await screen.findByRole("button", { name: /Messages/ }));
  await userEvent.click(screen.getByRole("button", { name: /bobby/ }));
  expect(screen.getByText(/Someone else you know uses this name/)).toBeTruthy();
  expect(screen.queryByLabelText("Message")).toBeNull();
  await userEvent.click(screen.getByRole("button", { name: "Accept bobby" }));
  expect(await screen.findByLabelText("Message")).toBeTruthy();
  await userEvent.click(screen.getByText("Verify, mute, block or delete"));
  await userEvent.click(screen.getByRole("button", { name: "Block bobby" }));
  expect(await screen.findByRole("button", { name: "Unblock bobby" })).toBeTruthy();
  expect(screen.queryByLabelText("Message")).toBeNull();
});

test("Bluetooth problems are explained, and the route is shown", async () => {
  const near = { id: bobby.id, username: "bobby", short_code: bobby.short_code, route: "bluetooth" as const, typing: false, typing_in: null };
  const turn = vi.fn(({ enabled }: Record<string, unknown>) =>
    snapshot(ready, false, enabled ? { bluetooth: "turned_off" } : {}),
  );
  let current = snapshot(ready);
  backend({ load: () => current, set_bluetooth: turn, messages: () => [] });
  render(<App />);
  await userEvent.click(await screen.findByRole("button", { name: "Turn on Bluetooth" }));
  expect(await screen.findByText("Turned off in this device's settings")).toBeTruthy();
  expect(screen.queryByText("Connect by address")).toBeNull();
  current = snapshot(ready, false, { bluetooth: "on", nearby: [near], conversations: [bobby] });
  events.changed();
  expect(await screen.findByText("over Bluetooth")).toBeTruthy();
  await userEvent.click(screen.getByRole("button", { name: "Message" }));
  expect(await screen.findByText(/Connected over Bluetooth/)).toBeTruthy();
  await userEvent.click(screen.getByRole("button", { name: "Dashboard" }));
  await userEvent.click(screen.getByRole("button", { name: "Turn off Bluetooth" }));
  expect(turn).toHaveBeenLastCalledWith({ enabled: false });
});

test("carrying messages is off until turned on, and says what others can see", async () => {
  const setRelay = vi.fn(({ enabled }: Record<string, unknown>) =>
    snapshot(ready, false, { relay: enabled as boolean, carried: 2 }),
  );
  backend({ load: () => snapshot(ready), set_relay: setRelay });
  render(<App />);
  await userEvent.click(await screen.findByRole("button", { name: /Settings/ }));
  const box = screen.getByRole("checkbox", { name: "Carry messages between my contacts" });
  expect(box).toHaveProperty("checked", false);
  expect(screen.getByText(/can see who it is from/)).toBeTruthy();
  expect(screen.queryByText(/waiting here for others/)).toBeNull();
  await userEvent.click(box);
  expect(setRelay).toHaveBeenCalledWith({ enabled: true });
  expect(await screen.findByText("Messages waiting here for others: 2")).toBeTruthy();
});

test("an alert is reviewed before it goes to all contacts", async () => {
  const carla = { ...bobby, id: "ca1", username: "carla" };
  const stranger = { ...bobby, id: "5tr", username: "stranger", relationship: "request" as const };
  const now = snapshot(ready, false, { conversations: [bobby, carla, stranger] });
  const send = vi.fn((_: Record<string, unknown>) => now);
  backend({ load: () => now, alerts: () => [], send_alert: send });
  render(<App />);
  await userEvent.click(await screen.findByRole("button", { name: "Emergency" }));
  expect(screen.getByText(/can't reach emergency services/)).toBeTruthy();
  expect(screen.getByRole("button", { name: "Review alert" })).toHaveProperty("disabled", true);
  await userEvent.click(screen.getByRole("radio", { name: "I need medical help" }));
  await userEvent.type(screen.getByRole("textbox"), "by the river");
  await userEvent.click(screen.getByRole("button", { name: "Review alert" }));
  expect(send).not.toHaveBeenCalled();
  expect(screen.getByText(/To your contacts \(2\): bobby, carla\. Connected now: 0\./)).toBeTruthy();
  expect(screen.getByText(/location is not included/)).toBeTruthy();
  await userEvent.click(screen.getByRole("button", { name: "Send alert" }));
  expect(send).toHaveBeenCalledWith({ alert: "medical", text: "by the river" });
  expect(await screen.findByRole("button", { name: "Review alert" })).toBeTruthy();
});

test("a received alert is announced and says whether the sender is verified", async () => {
  const note: AlertNote = {
    contact: "b0b", username: "bobby", verified: false, outgoing: false, alert: "danger", text: "<b>flood</b>",
    sent_at_ms: 1, received_at_ms: 2, state: "delivered",
  };
  const mine = { ...note, outgoing: true, alert: "help" as const, text: "", sent_at_ms: 3 };
  backend({
    load: () => snapshot(ready, false, { conversations: [bobby], unread_alerts: 1 }),
    alerts: () => [note, mine, { ...mine, contact: "ca1", username: "carla", state: "queued" }],
  });
  render(<App />);
  await userEvent.click(await screen.findByRole("button", { name: "Show alert" }));
  expect(await screen.findByText("bobby: Danger nearby")).toBeTruthy();
  expect(screen.getByText("<b>flood</b>")).toBeTruthy();
  expect(screen.getByText(/Not verified: this could be someone else/)).toBeTruthy();
  expect(screen.getByText("Delivered to 1 of 2")).toBeTruthy();
  expect(screen.queryByRole("button", { name: "Show alert" })).toBeNull();
});

test("messages are not read while the window is hidden", async () => {
  const hidden = vi.spyOn(document, "hidden", "get").mockReturnValue(true);
  const messages = vi.fn(() => []);
  backend({ load: () => snapshot(ready, false, { conversations: [{ ...bobby, last_alert: "safe", last_text: "" }] }), messages });
  render(<App />);
  await userEvent.click(await screen.findByRole("button", { name: "Messages" }));
  await userEvent.click(screen.getByRole("button", { name: /bobby\s*I am safe/ }));
  expect(messages).not.toHaveBeenCalled();
  hidden.mockReturnValue(false);
  act(() => void document.dispatchEvent(new Event("visibilitychange")));
  expect(messages).toHaveBeenCalled();
  hidden.mockRestore();
});

const street: Group = {
  id: "9r0",
  name: "Street",
  status: "member",
  owned: true,
  owner: "",
  members: [
    { id: "me", username: "pibu", joined: true, owner: true, ourselves: true, contact: false, short_code: "AAAA-1111-2222-3333", picture: 0 },
    { id: "b0b", username: "bobby", joined: true, owner: false, ourselves: false, contact: true, short_code: "BBBB-1111-2222-3333", picture: 0 },
    { id: "ca1", username: "carol", joined: true, owner: false, ourselves: false, contact: false, short_code: "CCCC-1111-2222-3333", picture: 0 },
  ],
  unread: 0,
  muted: false,
  last_text: null,
  last_at_ms: 1,
};

test("a group is made from chosen contacts, and sending shows each delivery", async () => {
  let groups: Group[] = [];
  let sent: GroupMessage[] = [];
  const create = vi.fn((_: Record<string, unknown>) => {
    groups = [street];
    return street.id;
  });
  const send = vi.fn(({ text }: Record<string, unknown>) => {
    const copies = [{ username: "bobby", state: "delivered", file: null }, { username: "dave", state: "queued", file: null }];
    sent = [{ id: "1", outgoing: true, username: "bobby", text: String(text), created_at_ms: 1, contact: "b0b", file: null, copies }];
  });
  backend({
    load: () => snapshot(ready, false, { conversations: [bobby], groups }),
    create_group: create,
    group_messages: () => sent,
    send_group_text: send,
  });
  render(<App />);
  await userEvent.click(await screen.findByRole("button", { name: "Messages" }));
  await userEvent.click(screen.getByRole("button", { name: "New group" }));
  await userEvent.type(screen.getByLabelText("Name of the group"), "Street");
  await userEvent.click(screen.getByLabelText("bobby"));
  await userEvent.click(screen.getByRole("button", { name: "Create group" }));
  expect(create).toHaveBeenCalledWith({ name: "Street", people: ["b0b"] });
  // Carol is in the group but not a contact, and the app says what that means.
  expect(await screen.findByText(/carol won't get your messages/)).toBeTruthy();
  await userEvent.type(await screen.findByLabelText("Message"), "hello all");
  await userEvent.click(screen.getByRole("button", { name: "Send" }));
  expect(send).toHaveBeenCalledWith({ group: "9r0", text: "hello all" });
  expect(await screen.findByText("Delivered to 1 of 2")).toBeTruthy();
  expect(screen.getByText("dave: Waiting to connect")).toBeTruthy();
});

test("an invitation must be accepted before writing, and closing a group asks first", async () => {
  let groups: Group[] = [{ ...street, owned: false, owner: "bobby", status: "invited" }];
  const answer = vi.fn((_: Record<string, unknown>) => {
    groups = [street];
    return snapshot(ready, false, { conversations: [bobby], groups });
  });
  backend({
    load: () => snapshot(ready, false, { conversations: [bobby], groups }),
    group_messages: () => [],
    answer_group: answer,
  });
  render(<App />);
  await userEvent.click(await screen.findByRole("button", { name: "Messages" }));
  await userEvent.click(screen.getByRole("button", { name: /Street/ }));
  expect(screen.getByText(/bobby invites you/)).toBeTruthy();
  expect(screen.queryByLabelText("Message")).toBeNull();
  await userEvent.click(screen.getByRole("button", { name: "Join group" }));
  expect(answer).toHaveBeenLastCalledWith({ group: "9r0", join: true });
  expect(await screen.findByLabelText("Message")).toBeTruthy();
  await userEvent.click(screen.getByRole("button", { name: "Close group" }));
  expect(answer).toHaveBeenCalledTimes(1);
  await userEvent.click(screen.getByRole("button", { name: "Close it for everyone" }));
  expect(answer).toHaveBeenLastCalledWith({ group: "9r0", join: false });
});

test("a place is shown before it is sent, and only then sent", async () => {
  const sent = vi.fn((_: Record<string, unknown>) => undefined);
  backend({ load: () => snapshot(ready, false, { conversations: [bobby] }), messages: () => [], send_place: sent });
  render(<App />);
  await userEvent.click(await screen.findByRole("button", { name: "Messages" }));
  await userEvent.click(screen.getByRole("button", { name: "bobby" }));
  // On a computer the place has its own button next to the paper clip.
  await userEvent.click(screen.getByRole("button", { name: "Share a place" }));
  const field = screen.getByLabelText("Latitude and longitude");
  await userEvent.type(field, "near the bridge");
  await userEvent.click(screen.getByRole("button", { name: "Review place" }));
  expect(screen.getByText(/Write it like this/)).toBeTruthy();
  await userEvent.clear(field);
  await userEvent.type(field, "-12.5, 77.25");
  await userEvent.click(screen.getByRole("button", { name: "Review place" }));
  expect(screen.getByText("-12.50000, 77.25000")).toBeTruthy();
  expect(sent).not.toHaveBeenCalled();
  await userEvent.click(screen.getByRole("button", { name: "Send place" }));
  expect(sent).toHaveBeenCalledWith({
    id: "b0b",
    place: { latitude: -12.5, longitude: 77.25, accuracy_m: null, taken_at_ms: expect.any(Number) },
  });
  expect(await screen.findByLabelText("Message")).toBeTruthy();
});

test("messages are deleted only after asking", async () => {
  let messages: Message[] = [{ id: "1", outgoing: false, text: "secret", created_at_ms: 1, state: "delivered", alert: null, place: null, file: null }];
  const remove = vi.fn((_: Record<string, unknown>) => {
    messages = [];
    return snapshot(ready, false, { conversations: [{ ...bobby }] });
  });
  backend({ load: () => snapshot(ready, false, { conversations: [bobby] }), messages: () => messages, delete_messages: remove });
  render(<App />);
  await userEvent.click(await screen.findByRole("button", { name: "Messages" }));
  await userEvent.click(screen.getByRole("button", { name: "bobby" }));
  await screen.findByText("secret");
  await userEvent.click(screen.getByRole("button", { name: "Delete messages" }));
  expect(screen.getByText(/bobby keeps any copies/)).toBeTruthy();
  expect(remove).not.toHaveBeenCalled();
  await userEvent.click(screen.getByRole("button", { name: "Delete now" }));
  expect(remove).toHaveBeenCalledWith({ id: "b0b" });
  await vi.waitFor(() => expect(screen.queryByText("secret")).toBeNull());
});

test("a file is offered in parts, and only after asking", async () => {
  const sent: string[] = [];
  const finished = vi.fn((_: Record<string, unknown>) => undefined);
  backend({
    load: () => snapshot(ready, false, { conversations: [bobby] }),
    messages: () => [],
    begin_file: ({ name, size }) => (expect([name, size]).toEqual(["notes.txt", 1_048_579]), 7),
    add_file_part: ({ token, part }) => void (expect(token).toBe(7), sent.push(part as string)),
    finish_file: finished,
  });
  render(<App />);
  await userEvent.click(await screen.findByRole("button", { name: "Messages" }));
  await userEvent.click(screen.getByRole("button", { name: "bobby" }));
  // On a computer the paper clip opens the file window straight away (no phone menu);
  // a chosen file is shown before it is sent.
  const picker = screen.getByLabelText("File to send") as HTMLInputElement;
  const opened = vi.spyOn(picker, "click").mockImplementation(() => undefined);
  await userEvent.click(await screen.findByRole("button", { name: "Attach" }));
  expect(opened).toHaveBeenCalled();
  expect(screen.queryByRole("menuitem")).toBeNull();
  await userEvent.upload(screen.getByLabelText("File to send"), new File(["a".repeat(1_048_576), "end"], "notes.txt"));
  expect(screen.getByText("Choose another")).toBeTruthy();
  expect(screen.getByText("notes.txt · 1.0 MB")).toBeTruthy();
  expect(screen.getByText(/Send notes.txt \(1.0 MB\) to bobby\?/)).toBeTruthy();
  expect(sent).toEqual([]);
  await userEvent.click(screen.getByRole("button", { name: "Send file" }));
  await vi.waitFor(() => expect(finished).toHaveBeenCalledWith({ token: 7 }));
  expect(sent.map((part) => atob(part).length)).toEqual([1_048_576, 3]);
  expect(atob(sent[1]!)).toBe("end");
});

test("a file that was offered is accepted, warned about and saved", async () => {
  let state = "offered";
  const answer = vi.fn((_: Record<string, unknown>) => {
    state = "received";
    return snapshot(ready, false, { conversations: [{ ...bobby }] });
  });
  backend({
    load: () => snapshot(ready, false, { conversations: [bobby] }),
    messages: () => [
      {
        id: "f1", outgoing: false, text: "setup.exe", created_at_ms: 1, state: "delivered", alert: null, place: null,
        file: { size: 2_500_000, state, done: 0, warning: "program", needs_wifi: true },
      },
    ],
    answer_file: answer,
    save_file: () => "setup (2).exe",
  });
  render(<App />);
  await userEvent.click(await screen.findByRole("button", { name: "Messages" }));
  await userEvent.click(screen.getByRole("button", { name: "bobby" }));
  await screen.findByText("setup.exe");
  expect(screen.getByText(/2.5 MB · Wants to send you this file/)).toBeTruthy();
  expect(screen.getByText(/can run a program/)).toBeTruthy();
  expect(screen.queryByRole("button", { name: "Save" })).toBeNull();
  await userEvent.click(screen.getByRole("button", { name: "Accept file" }));
  expect(answer).toHaveBeenCalledWith({ id: "b0b", message: "f1", outgoing: false, answer: "accept" });
  await userEvent.click(await screen.findByRole("button", { name: "Save" }));
  expect(await screen.findByText("Saved in Downloads as setup (2).exe")).toBeTruthy();
});

test("typing is shown to a contact, and theirs is shown here", async () => {
  const typing = vi.fn((_: Record<string, unknown>) => undefined);
  let theirs = false;
  backend({
    load: () =>
      snapshot(ready, false, {
        conversations: [bobby],
        nearby: [{ id: "b0b", username: "bobby", short_code: "BBBB", route: "lan", typing: theirs, typing_in: null }],
      }),
    messages: () => [],
    send_text: () => undefined,
    typing,
  });
  render(<App />);
  await userEvent.click(await screen.findByRole("button", { name: "Messages" }));
  await userEvent.click(screen.getByRole("button", { name: "bobby, online" }));
  await screen.findByText(/Connected over/);
  await userEvent.type(screen.getByLabelText("Message"), "hello");
  expect(typing.mock.calls).toEqual([[{ id: "b0b", now: true }]]);
  await userEvent.click(screen.getByRole("button", { name: "Send" }));
  expect(typing).toHaveBeenLastCalledWith({ id: "b0b", now: false });
  expect(typing).toHaveBeenCalledTimes(2);

  theirs = true;
  act(() => events.changed());
  expect(await screen.findByText("bobby is typing…")).toBeTruthy();
  expect(screen.getByText("Typing…")).toBeTruthy();
  // Nothing more arrives, so the page looks again by itself.
  theirs = false;
  await vi.waitFor(() => expect(screen.queryByText("bobby is typing…")).toBeNull(), 4000);
});

test("a search finds names and messages, and opens the message", async () => {
  Element.prototype.scrollIntoView = vi.fn();
  const message = (id: string, text: string): Message => ({
    id, text, outgoing: false, created_at_ms: 1, state: "delivered", alert: null, place: null, file: null,
  });
  // The message is older than the first ones that are loaded.
  const all = [message("old", "The key is under the mat"), ...Array.from({ length: 300 }, (_, n) => message(`m${n}`, `text ${n}`))];
  const search = vi.fn(() => [
    { chat: "b0b", message: "old", outgoing: false, text: all[0]!.text, created_at_ms: 1 },
    { chat: "unknown", message: "x", outgoing: false, text: "key", created_at_ms: 1 },
  ]);
  backend({
    load: () => snapshot(ready, false, { conversations: [bobby] }),
    messages: ({ limit }) => all.slice(-(limit as number)),
    search,
  });
  render(<App />);
  await userEvent.click(await screen.findByRole("button", { name: "Messages" }));
  const box = screen.getByLabelText("Search names and messages");
  await userEvent.type(box, "KEY");
  const found = await screen.findByRole("button", { name: /under the mat/ });
  expect(screen.getAllByRole("list")[0]!.querySelectorAll("button")).toHaveLength(1);
  await userEvent.click(found);
  const item = await screen.findByText("The key is under the mat", { selector: ".bubble" });
  expect(item.closest("li")!.className).toContain("found");
  expect(search).toHaveBeenLastCalledWith({ words: "KEY" });
  await userEvent.clear(box);
  await userEvent.type(box, "bob");
  expect((await screen.findAllByRole("button", { name: "bobby" })).length).toBeGreaterThan(0);
});

test("a contact can be muted, and the list shows it", async () => {
  let muted = false;
  backend({
    load: () => snapshot(ready, false, { conversations: [{ ...bobby, muted }] }),
    messages: () => [],
    set_muted: (args) => {
      muted = args.muted as boolean;
      return snapshot(ready, false, { conversations: [{ ...bobby, muted }] });
    },
  });
  render(<App />);
  await userEvent.click(await screen.findByRole("button", { name: "Messages" }));
  await userEvent.click(screen.getByRole("button", { name: /bobby/ }));
  await userEvent.click(screen.getByText("Verify, mute, block or delete"));
  await userEvent.click(screen.getByRole("button", { name: "Mute notifications" }));
  expect(await screen.findByRole("img", { name: "Muted" })).toBeTruthy();
  expect(screen.getByRole("button", { name: "Allow notifications" })).toBeTruthy();
});

test("a received picture is opened only on request, and a message can be deleted", async () => {
  URL.createObjectURL = vi.fn(() => "blob:made");
  URL.revokeObjectURL = vi.fn();
  const cat: Message = {
    id: "c", text: "cat.png", outgoing: false, created_at_ms: 1, state: "delivered", alert: null, place: null,
    file: { size: 1000, state: "received", done: 1000, warning: null, needs_wifi: false },
  };
  let messages: Message[] = [cat, { ...cat, id: "t", text: "hello", file: null }];
  const picture = vi.fn(() => ["image/png", btoa("x")]);
  const remove = vi.fn(({ message }: Record<string, unknown>) => {
    messages = messages.filter(({ id }) => id !== message);
    return snapshot(ready, false, { conversations: [bobby] });
  });
  backend({
    load: () => snapshot(ready, false, { conversations: [bobby] }),
    messages: () => messages,
    files: () => ({ used: 1000, limit: 2_000_000, files: [{ contact: "b0b", chat: "b0b", username: "bobby", message: cat }] }),
    picture,
    delete_message: remove,
  });
  render(<App />);
  await userEvent.click(await screen.findByRole("button", { name: "Messages" }));
  await userEvent.click(screen.getByRole("button", { name: /bobby/ }));
  const show = await screen.findByRole("button", { name: "Show picture" });
  expect(picture).not.toHaveBeenCalled();
  await userEvent.click(show);
  expect((await screen.findByRole("img", { name: "cat.png" })).getAttribute("src")).toBe("blob:made");

  await userEvent.click(screen.getByRole("button", { name: "hello" }));
  await userEvent.click(screen.getByRole("button", { name: "Delete from this device" }));
  expect(remove).toHaveBeenCalledWith({ chat: "b0b", message: "t", outgoing: false });
  await vi.waitFor(() => expect(screen.queryByText("hello")).toBeNull());

  await userEvent.click(screen.getByRole("button", { name: "All files" }));
  expect(await screen.findByText("1.0 KB of 2.0 MB used on this device")).toBeTruthy();
  expect(screen.getByText(/From bobby/)).toBeTruthy();
});

test("old messages are deleted only after a clear question", async () => {
  const keep = vi.fn(({ days }: Record<string, unknown>) => snapshot(ready, false, { keep_days: days as number }));
  backend({ load: () => snapshot(ready), set_keep_days: keep });
  render(<App />);
  await userEvent.click(await screen.findByRole("button", { name: "Settings" }));
  await userEvent.selectOptions(screen.getByLabelText("Keep messages on this device"), "30 days");
  expect(keep).not.toHaveBeenCalled();
  expect(screen.getByText(/older than 30 days from this device/)).toBeTruthy();
  await userEvent.click(screen.getByRole("button", { name: "Delete older messages" }));
  expect(keep).toHaveBeenCalledWith({ days: 30 });
  expect((screen.getByLabelText("Keep messages on this device") as HTMLSelectElement).value).toBe("30");
});

test("a voice note is held to record, locked by sliding up, and sent as a file", async () => {
  URL.createObjectURL = vi.fn(() => "blob:made");
  URL.revokeObjectURL = vi.fn();
  const track = { stop: vi.fn() };
  const ask = vi.fn(async () => ({ getTracks: () => [track] }));
  Object.defineProperty(navigator, "mediaDevices", { configurable: true, value: { getUserMedia: ask } });
  vi.stubGlobal("MediaRecorder", class {
    state = "inactive";
    ondataavailable?: (event: { data: Blob }) => void;
    onstop?: () => void;
    start() { this.state = "recording"; }
    stop() {
      this.state = "inactive";
      this.ondataavailable?.({ data: new Blob(["sound"]) });
      this.onstop?.();
    }
  });
  const begin = vi.fn((_: Record<string, unknown>) => 7);
  backend({
    load: () => snapshot(ready, false, { conversations: [bobby] }),
    messages: () => [],
    begin_file: begin,
    add_file_part: () => null,
    finish_file: () => null,
  });
  render(<App />);
  await userEvent.click(await screen.findByRole("button", { name: "Messages" }));
  await userEvent.click(screen.getByRole("button", { name: /bobby/ }));
  // Typing turns the microphone into Send, and back.
  const mic = () => screen.getByRole("button", { name: "Record a voice note" });
  await userEvent.type(screen.getByLabelText("Message"), "hi");
  expect(screen.queryByRole("button", { name: "Record a voice note" })).toBeNull();
  expect(screen.getByRole("button", { name: "Send" })).toBeTruthy();
  await userEvent.clear(screen.getByLabelText("Message"));
  expect(ask).not.toHaveBeenCalled();

  // The first time, the app asks in its own dialog before the system is asked.
  localStorage.removeItem("fh-microphone-allowed");
  fireEvent.keyDown(mic(), { key: "Enter" });
  const question = await screen.findByRole("dialog", { name: "Microphone" });
  expect(question.textContent).toContain("needs the microphone");
  await userEvent.click(screen.getByRole("button", { name: "Not now" }));
  expect(screen.queryByRole("dialog", { name: "Microphone" })).toBeNull();
  expect(ask).not.toHaveBeenCalled();
  localStorage.setItem("fh-microphone-allowed", "yes");

  // A short tap explains instead of recording.
  fireEvent.pointerDown(mic(), { pointerId: 1, clientX: 300, clientY: 500 });
  fireEvent.pointerUp(mic(), { pointerId: 1, clientX: 300, clientY: 500 });
  expect(await screen.findByText("Hold to record, let go to send")).toBeTruthy();
  expect(begin).not.toHaveBeenCalled();

  // Held and slid up: locked, so it keeps recording after the finger is lifted.
  fireEvent.pointerDown(mic(), { pointerId: 2, clientX: 300, clientY: 500 });
  expect(await screen.findByText("0:00")).toBeTruthy();
  fireEvent.pointerMove(screen.getByRole("button", { name: /Let go to send/ }), { pointerId: 2, clientX: 300, clientY: 400 });
  expect(await screen.findByRole("button", { name: "Delete recording" })).toBeTruthy();
  // Leaving the app throws the recording away.
  const hidden = vi.spyOn(document, "hidden", "get").mockReturnValue(true);
  act(() => void document.dispatchEvent(new Event("visibilitychange")));
  hidden.mockRestore();
  await vi.waitFor(() => expect(track.stop).toHaveBeenCalled());
  await screen.findByRole("button", { name: "Record a voice note" });
  expect(begin).not.toHaveBeenCalled();

  // Locked again, then sent with the send button.
  fireEvent.keyDown(mic(), { key: "Enter" });
  await userEvent.click(await screen.findByRole("button", { name: "Send voice note" }));
  await vi.waitFor(() => expect(begin).toHaveBeenCalled());
  expect(begin.mock.calls[0]![0]).toMatchObject({ id: "b0b", name: expect.stringMatching(/^Voice note [-0-9 .]+\.webm$/), size: 5 });
  vi.unstubAllGlobals();
});

test("a file in a group shows who has it, and can be taken back", async () => {
  const file = { size: 2_000_000, state: "offered", done: 0, warning: null, needs_wifi: true };
  const own = {
    id: "f1", outgoing: true, contact: "b0b", username: "bobby", text: "map.pdf", created_at_ms: 1, file,
    copies: [
      { username: "bobby", state: "delivered", file: "received" },
      { username: "carol", state: "queued", file: "offered" },
    ],
  };
  const theirs = { ...own, id: "f2", outgoing: false, text: "list.txt", copies: [] };
  const groups = [{ ...street, members: street.members.map((member) => ({ ...member, contact: true, joined: true })) }];
  const nearby = [{ id: "b0b", username: "bobby", short_code: "BBBB", route: "lan" as const, typing: false, typing_in: "9r0" }];
  const answer = vi.fn((_: Record<string, unknown>) => snapshot(ready, false, { groups, nearby }));
  backend({ load: () => snapshot(ready, false, { groups, nearby }), group_messages: () => [own, theirs], answer_file: answer });
  render(<App />);
  await userEvent.click(await screen.findByRole("button", { name: "Messages" }));
  await userEvent.click(screen.getByRole("button", { name: /Street/ }));
  expect(await screen.findByText(/1 of 2 have all of it/)).toBeTruthy();
  expect(screen.getByText("bobby is typing…")).toBeTruthy();
  expect(screen.getByText("bobby: has all of it")).toBeTruthy();
  await userEvent.click(screen.getByRole("button", { name: "Cancel file" }));
  expect(answer).toHaveBeenLastCalledWith({ id: "9r0", message: "f1", outgoing: true, answer: "stop" });
  await userEvent.click(screen.getByRole("button", { name: "Accept file" }));
  expect(answer).toHaveBeenLastCalledWith({ id: "b0b", message: "f2", outgoing: false, answer: "accept" });
  expect(screen.getByRole("button", { name: "Record a voice note" })).toBeTruthy();
});

test("a short guide is offered, never forced, and stays available", async () => {
  backend({ load: () => snapshot(ready, false, { waiting: 2 }) });
  render(<App />);
  expect(await screen.findByText("2 messages")).toBeTruthy();
  await userEvent.click(screen.getByRole("button", { name: "Show the guide" }));
  while (screen.queryByRole("button", { name: "Next" })) await userEvent.click(screen.getByRole("button", { name: "Next" }));
  expect(screen.getByText(/doesn't call the police/)).toBeTruthy();
  await userEvent.click(screen.getByRole("button", { name: "Done" }));
  await userEvent.click(screen.getByRole("button", { name: "Settings" }));
  expect(screen.getByRole("button", { name: "Show the guide" })).toBeTruthy();
  await userEvent.click(screen.getByRole("button", { name: "Licences of the software used" }));
  const licences = await vi.waitFor(() => screen.getByLabelText("Licences"), { timeout: 10_000 });
  expect(licences.textContent).toContain("Third-party software");
}, 20_000);

test("a new person can choose the internet, and a code adds someone far away", async () => {
  const on = snapshot(ready, false, { internet: "on" });
  const added = snapshot(ready, false, { internet: "on", expected: [{ id: "far", short_code: "FAAA-1111" }] });
  backend({
    load: () => snapshot({ state: "needs_profile" }),
    create_profile: () => snapshot(ready),
    set_internet: () => on,
    add_by_code: ({ code }) => {
      if (code === "nonsense") throw "code_invalid";
      return added;
    },
    stop_expecting: () => on,
  });
  render(<App />);
  expect((await screen.findByRole<HTMLInputElement>("checkbox", { name: /internet/ })).checked).toBe(true);
  await userEvent.type(screen.getByLabelText("Username"), "alice");
  await userEvent.click(screen.getByRole("button", { name: "Create identity" }));
  expect((await screen.findByLabelText<HTMLInputElement>("Your code")).value).toBe("FH.own-code");
  const field = screen.getByLabelText("Their code");
  await userEvent.type(field, "nonsense");
  await userEvent.click(screen.getByRole("button", { name: "Add person" }));
  expect(await screen.findByText(/isn't a complete FINAL-HOPE code/)).toBeTruthy();
  await userEvent.clear(field);
  await userEvent.type(field, "FH.theirs");
  await userEvent.click(screen.getByRole("button", { name: "Add person" }));
  await userEvent.click(await screen.findByRole("button", { name: "Stop waiting for FAAA-1111" }));
  expect(screen.queryByText("FAAA-1111")).toBeNull();
});

test("the phone says what Bluetooth needs and offers the next step", async () => {
  const fix = vi.fn();
  backend({
    load: () => snapshot(ready, false, { bluetooth: "turned_off" }),
    bluetooth_needs: () => "turn_on",
    fix_bluetooth: fix,
  });
  render(<App />);
  await userEvent.click(await screen.findByRole("button", { name: "Turn on the phone's Bluetooth" }));
  expect(fix).toHaveBeenCalled();
});

test("the username form says what is wrong while typing, with the same rules as the core", async () => {
  const { usernameProblem } = await import("./App");
  expect(usernameProblem("")).toBeUndefined();
  expect(usernameProblem("al")).toBe("username_too_short");
  expect(usernameProblem("9lives")).toBe("username_must_start_with_letter");
  expect(usernameProblem("ali ce")).toBe("username_invalid_character");
  expect(usernameProblem("é_x")).toBe("username_invalid_character");
  expect(usernameProblem("alice_")).toBe("username_bad_separator");
  expect(usernameProblem("a__b")).toBe("username_bad_separator");
  expect(usernameProblem("a".repeat(25))).toBe("username_too_long");
  expect(usernameProblem("Alice_2")).toBeUndefined();
  backend({ load: () => snapshot({ state: "needs_profile" }) });
  render(<App />);
  const field = await screen.findByLabelText("Username");
  await userEvent.type(field, "9x");
  expect(screen.getByRole("alert").textContent).toBe("Start with a letter.");
  expect(screen.getByText("2 of 24")).toBeTruthy();
  await userEvent.clear(field);
  await userEvent.type(field, "max_1");
  expect(screen.getByRole("alert").textContent).toBe("");
});

test("a diagnostics report is shown in full before it can be copied", async () => {
  const asked: string[] = [];
  backend({
    load: () => snapshot(ready),
    run_console: ({ input }) => {
      asked.push(input as string);
      return { kind: "text", text: "FINAL-HOPE 1.1.0 on windows x86_64\nWaiting here: 2" };
    },
  });
  const writeText = vi.fn(() => Promise.resolve());
  Object.defineProperty(navigator, "clipboard", { value: { writeText }, configurable: true });
  render(<App />);
  await userEvent.click(await screen.findByRole("button", { name: "Console" }));
  expect(screen.queryByRole("button", { name: "Copy this report" })).toBeNull();
  await userEvent.type(screen.getByLabelText("Command"), "diagnostics export{Enter}");
  expect(await screen.findByText(/Waiting here: 2/)).toBeTruthy();
  expect(asked).toEqual(["diagnostics"]);
  expect(writeText).not.toHaveBeenCalled();
  await userEvent.click(screen.getByRole("button", { name: "Copy this report" }));
  expect(writeText).toHaveBeenCalledWith("FINAL-HOPE 1.1.0 on windows x86_64\nWaiting here: 2");
  expect(await screen.findByText("Copied")).toBeTruthy();
});

test("a backup needs the same passphrase twice and says where it was saved", async () => {
  const asked: string[] = [];
  backend({
    load: () => snapshot(ready),
    export_backup: ({ passphrase }) => {
      asked.push(passphrase as string);
      return "finalhope-backup-2026-12-21.fhb";
    },
  });
  render(<App />);
  await userEvent.click(await screen.findByRole("button", { name: "Settings" }));
  const make = screen.getByRole("button", { name: "Make a backup" });
  await userEvent.type(screen.getByLabelText("Passphrase"), "short");
  expect(screen.getAllByRole("alert").some((a) => a.textContent === "Use a passphrase of at least 12 characters.")).toBe(true);
  await userEvent.type(screen.getByLabelText("Passphrase"), " but now long");
  await userEvent.type(screen.getByLabelText("The same passphrase again"), "short but now lonG");
  expect(screen.getAllByRole("alert").some((a) => a.textContent === "The two passphrases are not the same.")).toBe(true);
  expect((make as HTMLButtonElement).disabled).toBe(true);
  await userEvent.clear(screen.getByLabelText("The same passphrase again"));
  await userEvent.type(screen.getByLabelText("The same passphrase again"), "short but now long");
  await userEvent.click(make);
  expect(await screen.findByText("Saved in Downloads as finalhope-backup-2026-12-21.fhb")).toBeTruthy();
  expect(asked).toEqual(["short but now long"]);
});

test("a backup can be restored instead of making a new identity, and a wrong passphrase is explained", async () => {
  let tries = 0;
  backend({
    load: () => snapshot({ state: "needs_profile" }),
    restore_backup: ({ file, passphrase }) => {
      tries++;
      expect(file).toBe(btoa("sealed"));
      if (passphrase !== "river lamp seven") throw "backup_wrong";
      return snapshot(ready);
    },
  });
  render(<App />);
  await userEvent.click(await screen.findByRole("button", { name: "Restore from a backup" }));
  await userEvent.upload(screen.getByLabelText("Backup file"), new File(["sealed"], "x.fhb"));
  await userEvent.type(screen.getByLabelText("Passphrase"), "wrong words");
  await userEvent.click(screen.getByRole("button", { name: "Restore" }));
  expect(await screen.findByText(/passphrase is wrong, or the backup was changed/)).toBeTruthy();
  await userEvent.clear(screen.getByLabelText("Passphrase"));
  await userEvent.type(screen.getByLabelText("Passphrase"), "river lamp seven");
  await userEvent.click(screen.getByRole("button", { name: "Restore" }));
  expect(await screen.findByRole("button", { name: "Settings" })).toBeTruthy();
  expect(tries).toBe(2);
});

test("the maker's links are tidy rows that copy, and open nothing by themselves", async () => {
  const writeText = vi.fn(() => Promise.resolve());
  Object.defineProperty(navigator, "clipboard", { value: { writeText }, configurable: true });
  backend({ load: () => snapshot(ready) });
  render(<App />);
  await userEvent.click(await screen.findByRole("button", { name: "Settings" }));
  const rows = within(screen.getByRole("list", { name: "Reach the maker" })).getAllByRole("listitem");
  expect(rows.map((row) => row.textContent)).toEqual([
    "GitHubkosandra0/Final-HopeCopy",
    "Instagrami.have.lost.it.allCopy",
    "Telegram@i_am_the_last_passengerCopy",
    "Discord3.11.17Copy",
  ]);
  await userEvent.click(screen.getByRole("button", { name: "Copy Telegram: @i_am_the_last_passenger" }));
  expect(writeText).toHaveBeenCalledWith("https://t.me/i_am_the_last_passenger");
  expect(await within(rows[2]!).findByText("Copied")).toBeTruthy();
});

test("a recording has its own player with a position slider", async () => {
  const { Sound } = await import("./Picture");
  URL.createObjectURL = vi.fn(() => "blob:x");
  URL.revokeObjectURL = vi.fn();
  const play = vi.spyOn(HTMLMediaElement.prototype, "play").mockImplementation(function (this: HTMLMediaElement) {
    this.dispatchEvent(new Event("play"));
    return Promise.resolve();
  });
  render(<Sound blob={new Blob(["x"], { type: "audio/webm" })} name="Voice note" />);
  const group = await screen.findByRole("group", { name: "Voice note" });
  expect(group.querySelector("audio.sound")).toBeTruthy();
  expect(within(group).getByRole("slider", { name: "Position" })).toBeTruthy();
  expect(within(group).getByText("0:00 / 0:00")).toBeTruthy();
  await userEvent.click(within(group).getByRole("button", { name: "Play" }));
  expect(play).toHaveBeenCalled();
  expect(await within(group).findByRole("button", { name: "Pause" })).toBeTruthy();
  play.mockRestore();
});

test("on a PC, Settings offers starting with Windows and the tray", async () => {
  const set: unknown[] = [];
  backend({
    load: () => snapshot(ready),
    system_options: () => ({ notifications: null, unrestricted: null, starts_with_windows: false, stays_in_tray: true }),
    set_starts_with_windows: (args: unknown) => void set.push(args),
  });
  render(<App />);
  await userEvent.click(await screen.findByRole("button", { name: "Settings" }));
  const start = await screen.findByRole("checkbox", { name: "Start with Windows" });
  expect(screen.getByRole("checkbox", { name: "Keep running in the tray when the window is closed" })).toHaveProperty("checked", true);
  await userEvent.click(start);
  expect(set).toEqual([{ enabled: true }]);
});

test("on a phone, Settings says when notifications or battery limits get in the way", async () => {
  const opened: unknown[] = [];
  backend({
    load: () => snapshot(ready),
    system_options: () => ({ notifications: false, unrestricted: false, starts_with_windows: null, stays_in_tray: null }),
    open_system: (args: unknown) => void opened.push(args),
  });
  render(<App />);
  await userEvent.click(await screen.findByRole("button", { name: "Settings" }));
  expect(await screen.findByText(/you won't hear about new messages/)).toBeTruthy();
  await userEvent.click(screen.getByRole("button", { name: "Turn on" }));
  await userEvent.click(screen.getByRole("button", { name: "Lift limits" }));
  expect(opened).toEqual([{ which: "notifications" }, { which: "battery" }]);
});

test("checking for updates offers a checked install of a newer version", async () => {
  const installed: unknown[] = [];
  const file = { name: "FINAL-HOPE_9.0.0_x64-setup.exe", url: "https://github.com/kosandra0/Final-Hope/releases/download/v9.0.0/x", size: 6_300_000, sha256: "a".repeat(64) };
  backend({
    load: () => snapshot(ready),
    system_options: () => ({ notifications: null, unrestricted: null, starts_with_windows: false, stays_in_tray: false, checks_updates: false }),
    check_update: () => ({ version: "9.0.0", newer: true, page: "https://github.com/kosandra0/Final-Hope/releases/tag/v9.0.0", file }),
    install_update: (args: unknown) => void installed.push(args),
  });
  render(<App />);
  await userEvent.click(await screen.findByRole("button", { name: "Settings" }));
  expect(await screen.findByRole("checkbox", { name: "Check by itself once a day and tell me" })).toHaveProperty("checked", false);
  await userEvent.click(screen.getByRole("button", { name: "Check for updates" }));
  expect(await screen.findByText("Version 9.0.0 is ready")).toBeTruthy();
  await userEvent.click(screen.getByRole("button", { name: "Install" }));
  // Nothing about the file is passed: the app asks GitHub again itself.
  expect(installed).toHaveLength(1);
  expect(installed[0] ?? {}).not.toHaveProperty("file");
  expect(await screen.findByText(/The installer is open/)).toBeTruthy();
});

test("a theme can be chosen and is kept on this device", async () => {
  backend({ load: () => snapshot(ready) });
  render(<App />);
  await userEvent.click(await screen.findByRole("button", { name: "Settings" }));
  await userEvent.click(screen.getByRole("radio", { name: /Glitch/ }));
  expect(document.documentElement.dataset.theme).toBe("glitch");
  expect(localStorage.getItem("finalhope-theme")).toBe("glitch");
  await userEvent.click(screen.getByRole("radio", { name: /^Signal/ }));
  expect(document.documentElement.dataset.theme).toBe("signal");
});

test("a profile picture is chosen in Settings and shown on the dashboard and to contacts", async () => {
  const chosen: unknown[] = [];
  let picture = 0;
  const state = () => snapshot(ready, false, { picture, conversations: [{ ...bobby, picture: 3 }] });
  backend({
    load: state,
    set_picture: (args: Record<string, unknown>) => {
      chosen.push(args);
      picture = Number(args.picture);
      return state();
    },
  });
  const { container } = render(<App />);
  await userEvent.click(await screen.findByRole("button", { name: "Settings" }));
  expect((screen.getByRole("radio", { name: "None" }) as HTMLInputElement).checked).toBe(true);
  await userEvent.click(screen.getByRole("radio", { name: "Hex Wolf" }));
  expect(chosen).toEqual([{ picture: 8 }]);
  expect((screen.getByRole("radio", { name: "Hex Wolf" }) as HTMLInputElement).checked).toBe(true);
  await userEvent.click(screen.getByRole("button", { name: "Dashboard" }));
  expect(container.querySelector(".me .avatar.picture :is(video, img)")?.getAttribute("src")).toMatch(/^\/avatars\/8\./);
  await userEvent.click(screen.getByRole("button", { name: /^Messages/ }));
  expect(container.querySelector(".avatar.picture img")?.getAttribute("src")).toBe("/avatars/3.jpg");
});

test("search finds nearby people who are not added yet, and adds them", async () => {
  const added: unknown[] = [];
  const near = { id: "n1", username: "moscow_friend", short_code: "AAAA-BBBB", route: "internet", typing: false, typing_in: null };
  backend({ load: () => snapshot(ready, false, { nearby: [near] as Snapshot["nearby"] }), add_contact: (args: unknown) => void added.push(args), search: () => [] });
  render(<App />);
  await userEvent.click(await screen.findByRole("button", { name: "Messages" }));
  await userEvent.type(screen.getByRole("searchbox", { name: "Search names and messages" }), "moscow");
  const add = await screen.findByRole("button", { name: "Add moscow_friend" });
  // The search did find someone, so it must not also say it found nothing.
  await waitFor(() => expect(screen.queryByText("Searching…")).toBeNull());
  expect(screen.queryByText(/Nothing found/)).toBeNull();
  await userEvent.click(add);
  expect(added).toEqual([{ id: "n1" }]);
});

const said = (id: string, outgoing: boolean, text: string, extra: Partial<Message> = {}): Message => ({
  id, outgoing, text, created_at_ms: 1_700_000_000_000, state: "delivered", alert: null, place: null, file: null, ...extra,
});

test("a message can be answered, and the answer shows what it answers", async () => {
  const replies: unknown[] = [];
  const question = said("q1", false, "lunch at one?");
  backend({
    load: () => snapshot(ready, false, { conversations: [bobby] }),
    messages: () => [question, said("a1", true, "yes", { reply: { id: "q1", outgoing: false, text: "lunch at one?" } })],
    send_reply: (args: unknown) => void replies.push(args),
  });
  render(<App />);
  await userEvent.click(await screen.findByRole("button", { name: "Messages" }));
  await userEvent.click(screen.getByRole("button", { name: /bobby/ }));
  // The answer quotes the question, with who wrote it.
  const quote = await screen.findByRole("button", { name: "Answers bobby: lunch at one?" });
  expect(quote).toBeTruthy();

  await userEvent.click(screen.getByRole("button", { name: "lunch at one?" }));
  await userEvent.click(screen.getByRole("button", { name: "Reply" }));
  expect(screen.getByText("Replying to bobby")).toBeTruthy();
  await userEvent.type(screen.getByRole("textbox", { name: "Message" }), "see you there{Enter}");
  await vi.waitFor(() => expect(replies).toEqual([{ id: "b0b", text: "see you there", replyTo: "q1" }]));
  await vi.waitFor(() => expect(screen.queryByText("Replying to bobby")).toBeNull());
});

test("swiping a message to the right answers it, and the answer can be cancelled", async () => {
  backend({
    load: () => snapshot(ready, false, { conversations: [bobby] }),
    messages: () => [said("q1", false, "lunch at one?")],
  });
  render(<App />);
  await userEvent.click(await screen.findByRole("button", { name: "Messages" }));
  await userEvent.click(screen.getByRole("button", { name: /bobby/ }));
  const bubble = await screen.findByRole("button", { name: "lunch at one?" });
  fireEvent.pointerDown(bubble, { pointerId: 1, clientX: 10, clientY: 100, pointerType: "touch" });
  fireEvent.pointerMove(bubble, { pointerId: 1, clientX: 50, clientY: 104, pointerType: "touch" });
  fireEvent.pointerMove(bubble, { pointerId: 1, clientX: 100, clientY: 106, pointerType: "touch" });
  fireEvent.pointerUp(bubble, { pointerId: 1, clientX: 100, clientY: 106, pointerType: "touch" });
  expect(screen.getByText("Replying to bobby")).toBeTruthy();
  await userEvent.click(screen.getByRole("button", { name: "Don't reply" }));
  expect(screen.queryByText("Replying to bobby")).toBeNull();
  // A short or mostly upward move is scrolling, not a reply.
  fireEvent.pointerDown(bubble, { pointerId: 2, clientX: 10, clientY: 100, pointerType: "touch" });
  fireEvent.pointerMove(bubble, { pointerId: 2, clientX: 40, clientY: 20, pointerType: "touch" });
  fireEvent.pointerUp(bubble, { pointerId: 2, clientX: 40, clientY: 20, pointerType: "touch" });
  expect(screen.queryByText("Replying to bobby")).toBeNull();
});

test("a message the other person saw says when, to the second", async () => {
  const seenAt = new Date(2026, 11, 21, 13, 5, 22).getTime();
  backend({
    load: () => snapshot(ready, false, { conversations: [bobby] }),
    messages: () => [said("m1", true, "on my way", { seen_at_ms: seenAt }), said("m2", true, "almost there")],
  });
  render(<App />);
  await userEvent.click(await screen.findByRole("button", { name: "Messages" }));
  await userEvent.click(screen.getByRole("button", { name: /bobby/ }));
  const time = new Date(seenAt).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit", second: "2-digit" });
  expect(await screen.findByText(new RegExp(`Seen ${time}`))).toBeTruthy();
  expect(screen.getAllByText(/Delivered/)).toHaveLength(1);
});

test("people can stop telling others that they saw their messages", async () => {
  const asked: unknown[] = [];
  backend({
    load: () => snapshot(ready, false),
    set_shows_seen: (args: unknown) => {
      asked.push(args);
      return snapshot(ready, false, { shows_seen: false });
    },
  });
  render(<App />);
  await userEvent.click(await screen.findByRole("button", { name: "Settings" }));
  const box = screen.getByRole("checkbox", { name: "Tell contacts when I've seen their messages" });
  expect((box as HTMLInputElement).checked).toBe(true);
  await userEvent.click(box);
  expect(asked).toEqual([{ enabled: false }]);
  await vi.waitFor(() => expect((box as HTMLInputElement).checked).toBe(false));
});

test("people choose how much a notification shows", async () => {
  const asked: unknown[] = [];
  backend({
    load: () => snapshot(ready, false),
    set_notification_detail: (args: unknown) => {
      asked.push(args);
      return snapshot(ready, false, { notification_detail: "all" });
    },
  });
  render(<App />);
  await userEvent.click(await screen.findByRole("button", { name: "Settings" }));
  const group = screen.getByRole("radiogroup", { name: "What notifications show" });
  expect((within(group).getByRole("radio", { name: /Only "New message"/ }) as HTMLInputElement).checked).toBe(true);
  await userEvent.click(within(group).getByRole("radio", { name: /Who sent it and what it says/ }));
  expect(asked).toEqual([{ detail: "all" }]);
  await vi.waitFor(() =>
    expect((within(group).getByRole("radio", { name: /Who sent it and what it says/ }) as HTMLInputElement).checked).toBe(true),
  );
});

test("a locked app asks for its PIN before showing anything", async () => {
  const tried: unknown[] = [];
  backend({
    load: () => snapshot(ready, false, { app_lock: 4 }),
    unlock_app: (args) => {
      tried.push(args);
      if (args.pin !== "2580") throw "pin_wrong";
      return snapshot(ready, false, { app_lock: 4 });
    },
  });
  render(<App />);
  expect(await screen.findByRole("heading", { name: "Enter your PIN" })).toBeTruthy();
  expect(screen.queryByRole("navigation")).toBeNull();
  for (const digit of "1111") await userEvent.click(screen.getByRole("button", { name: digit }));
  expect(await screen.findByText("That isn't the PIN.")).toBeTruthy();
  expect(screen.getByLabelText("0 of 4 digits entered")).toBeTruthy();
  // The keyboard works too.
  await userEvent.keyboard("2580");
  await vi.waitFor(() => expect(tried).toEqual([{ pin: "1111" }, { pin: "2580" }]));
  expect(await screen.findByRole("navigation")).toBeTruthy();
});

test("the app lock is turned on with a PIN typed twice and a warning read", async () => {
  const set: unknown[] = [];
  backend({
    load: () => snapshot(ready, false),
    set_app_lock: (args) => {
      set.push(args);
      return snapshot(ready, false, { app_lock: 6 });
    },
  });
  render(<App />);
  await userEvent.click(await screen.findByRole("button", { name: "Settings" }));
  await userEvent.click(screen.getByRole("button", { name: "Turn on app lock" }));
  await userEvent.click(screen.getByRole("radio", { name: "6 digits" }));
  await userEvent.type(screen.getByLabelText("New PIN"), "135790");
  await userEvent.type(screen.getByLabelText("The same PIN again"), "135791");
  const turnOn = screen.getByRole("button", { name: "Turn on" });
  expect((turnOn as HTMLButtonElement).disabled).toBe(true);
  await userEvent.click(screen.getByRole("checkbox", { name: /forgotten PIN can't be reset/ }));
  await userEvent.click(turnOn);
  expect(await screen.findByText("The two PINs differ.")).toBeTruthy();
  expect(set).toEqual([]);
  await userEvent.clear(screen.getByLabelText("The same PIN again"));
  await userEvent.type(screen.getByLabelText("The same PIN again"), "135790");
  await userEvent.click(turnOn);
  expect(set).toEqual([{ current: null, pin: "135790" }]);
  expect(await screen.findByRole("button", { name: "Turn off app lock" })).toBeTruthy();
});

test("someone far away is found by username, shown with a warning, and added", async () => {
  const added: unknown[] = [];
  backend({
    load: () => snapshot(ready, false, { internet: "on" }),
    find_by_name: ({ name }) => {
      if (name === "nobody") throw "name_not_found";
      return "FH.found-code";
    },
    add_by_code: (args) => {
      added.push(args);
      return snapshot(ready, false, { internet: "on" });
    },
  });
  render(<App />);
  const field = await screen.findByLabelText("Or find them by username");
  await userEvent.type(field, "nobody");
  await userEvent.click(screen.getByRole("button", { name: "Find" }));
  expect(await screen.findByText(/Nobody can be found by that username/)).toBeTruthy();
  await userEvent.clear(field);
  await userEvent.type(field, "bobby");
  await userEvent.click(screen.getByRole("button", { name: "Find" }));
  expect(await screen.findByText("Found a code for bobby")).toBeTruthy();
  expect(screen.getByText(/Anyone could have put a code under this name/)).toBeTruthy();
  const found = screen.getByText("Found a code for bobby").closest("div")!.parentElement!;
  await userEvent.click(within(found).getByRole("button", { name: "Add person" }));
  expect(added).toEqual([{ code: "FH.found-code" }]);
  await vi.waitFor(() => expect(screen.queryByText("Found a code for bobby")).toBeNull());
});

test("being findable by username is off until chosen, with the warning", async () => {
  const asked: unknown[] = [];
  backend({
    load: () => snapshot(ready, false),
    set_findable_by_name: (args: unknown) => {
      asked.push(args);
      return snapshot(ready, false, { findable_by_name: true });
    },
  });
  render(<App />);
  await userEvent.click(await screen.findByRole("button", { name: "Settings" }));
  const box = screen.getByRole<HTMLInputElement>("checkbox", { name: "Let people find me by my username" });
  expect(box.checked).toBe(false);
  expect(screen.getByText(/A username isn't proof/)).toBeTruthy();
  await userEvent.click(box);
  expect(asked).toEqual([{ enabled: true }]);
  await vi.waitFor(() => expect(box.checked).toBe(true));
});

test("the update log lists every version from the changelog, marks this one, and is read once opened", async () => {
  localStorage.removeItem("finalhope-log-seen");
  backend({ load: () => snapshot(ready, false, { version: "1.3.1" }) });
  render(<App />);
  const open = await screen.findByRole("button", { name: "What's new (not read yet)" });
  await userEvent.click(open);
  const log = screen.getByRole("dialog", { name: "What's new" });
  expect(log.textContent).toContain("1.3.1");
  expect(log.textContent).toContain("1.0.0");
  expect(log.querySelector(".current h3")?.textContent).toContain("This version");
  await userEvent.keyboard("{Escape}");
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(screen.getByRole("button", { name: "What's new" })).toBe(document.activeElement);
});

test("the changelog is read into versions and kinds of change", () => {
  const releases = readChangelog("# Changelog\n\n## 2.0.0 (2027-01-01)\n\n- New: a thing\n- Fixed: a bug\n- Faster start\n\n## 1.9.0 (2026-12-01)\n\n- New: older\n");
  expect(releases.map((r) => r.version)).toEqual(["2.0.0", "1.9.0"]);
  expect(releases[0]!.changes).toEqual([
    { kind: "new", text: "a thing" },
    { kind: "fixed", text: "a bug" },
    { kind: "other", text: "Faster start" },
  ]);
});

test("the phone's update log never lists Windows-only changes, and the PC's never Android-only ones", () => {
  const releases = readChangelog("## 2.0.0 (2027-01-01)\n\n- New: both\n- [Windows] Fixed: title bar\n- [Android] New: battery\n\n## 1.9.0 (2026-12-01)\n\n- [Windows] New: only pc\n");
  expect(forPlatform(releases, "android")).toEqual([
    { version: "2.0.0", date: "2027-01-01", changes: [{ kind: "new", text: "both" }, { kind: "new", text: "battery", only: "android" }] },
  ]);
  expect(forPlatform(releases, "windows").map((r) => r.changes.map((c) => c.text))).toEqual([["both", "title bar"], ["only pc"]]);
  // The real changelog: nothing about Windows' window, title bar or right-click reaches the phone.
  const phone = forPlatform(readChangelog(changelogText), "android").flatMap((r) => r.changes.map((c) => c.text)).join("\n");
  expect(phone).not.toMatch(/title bar|round corners|right-click|Start with Windows|Windows shows a real notification|paper clip opens the file window/i);
});

test("the menu collapses to its icons, keeps every name for screen readers, and remembers it", async () => {
  localStorage.removeItem("finalhope-nav");
  backend({ load: () => snapshot(ready) });
  const { unmount } = render(<App />);
  await userEvent.click(await screen.findByRole("button", { name: "Collapse the menu" }));
  expect(document.querySelector("nav[data-collapsed]")).not.toBeNull();
  expect(screen.getByRole("button", { name: "Settings" })).toBeTruthy();
  expect(localStorage.getItem("finalhope-nav")).toBe("collapsed");
  unmount();
  render(<App />);
  const expand = await screen.findByRole("button", { name: "Expand the menu" });
  expect(expand.getAttribute("aria-expanded")).toBe("false");
  await userEvent.click(expand);
  expect(document.querySelector("nav[data-collapsed]")).toBeNull();
});

test("tapping a name shows who they are, the counts and their last seen", async () => {
  const info = vi.fn((_: Record<string, unknown>) => ({
    first_met_ms: Date.now(), last_seen_ms: null, last_seen_hidden: true,
    sent: 12, received: 9, files_sent: 2, files_received: 1, voice_sent: 3, voice_received: 4,
  }));
  backend({ load: () => snapshot(ready, false, { conversations: [bobby] }), messages: () => [], contact_info: info });
  render(<App />);
  await userEvent.click(await screen.findByRole("button", { name: "Messages" }));
  await userEvent.click(screen.getByRole("button", { name: "bobby" }));
  const opener = screen.getByRole("button", { name: "About bobby" });
  await userEvent.click(opener);
  const sheet = await screen.findByRole("dialog", { name: "bobby" });
  expect(info).toHaveBeenCalledWith({ id: "b0b" });
  expect(await within(sheet).findByText("Last seen: Hidden")).toBeTruthy();
  expect(within(sheet).getByText("Messages sent").nextSibling!.textContent).toBe("12");
  expect(within(sheet).getByText("Voice notes received").nextSibling!.textContent).toBe("4");
  expect(within(sheet).getByText(/First met Today/)).toBeTruthy();
  await userEvent.keyboard("{Escape}");
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(document.activeElement).toBe(opener);
});

test("a group's name opens its members, and a member who is a contact can be opened", async () => {
  const info = vi.fn((_: Record<string, unknown>) => ({
    first_met_ms: 1, last_seen_ms: Date.now(), last_seen_hidden: false,
    sent: 1, received: 1, files_sent: 0, files_received: 0, voice_sent: 0, voice_received: 0,
  }));
  backend({ load: () => snapshot(ready, false, { groups: [street] }), group_messages: () => [], contact_info: info });
  render(<App />);
  await userEvent.click(await screen.findByRole("button", { name: "Messages" }));
  await userEvent.click(screen.getByRole("button", { name: /Street/ }));
  await userEvent.click(screen.getByRole("button", { name: "About Street" }));
  const sheet = await screen.findByRole("dialog", { name: "Street" });
  const members = within(sheet).getByRole("list", { name: "Members" });
  expect(within(members).getAllByRole("button")).toHaveLength(3);
  expect(within(members).getByText("pibu (you)")).toBeTruthy();
  // carol is not a contact: only her name and code.
  await userEvent.click(within(members).getByRole("button", { name: /carol/ }));
  expect(await screen.findByText(/not one of your contacts/)).toBeTruthy();
  await userEvent.click(screen.getByRole("button", { name: "Close" }));
  await userEvent.click(within(await screen.findByRole("list", { name: "Members" })).getByRole("button", { name: /bobby/ }));
  expect(await screen.findByText(/Last seen: Today at/)).toBeTruthy();
  expect(info).toHaveBeenCalledWith({ id: "b0b" });
});

test("last seen and automatic downloads can be turned off in Settings", async () => {
  const last = vi.fn((_: Record<string, unknown>) => snapshot(ready, false, { shows_last_seen: false }));
  const auto = vi.fn((_: Record<string, unknown>) => snapshot(ready, false, { auto_download: false }));
  backend({ load: () => snapshot(ready), set_shows_last_seen: last, set_auto_download: auto });
  render(<App />);
  await userEvent.click(await screen.findByRole("button", { name: "Settings" }));
  await userEvent.click(screen.getByRole("checkbox", { name: "Let contacts see when I was last connected" }));
  expect(last).toHaveBeenCalledWith({ shown: false });
  await userEvent.click(screen.getByRole("checkbox", { name: "Get voice notes and pictures from contacts without asking" }));
  expect(auto).toHaveBeenCalledWith({ enabled: false });
});

test("a contact shows online with a dot while their device is connected, and not after", async () => {
  const near = { id: bobby.id, username: "bobby", short_code: bobby.short_code, route: "internet" as const, typing: false, typing_in: null };
  let current = snapshot(ready, false, { nearby: [near], conversations: [bobby] });
  backend({ load: () => current, messages: () => [] });
  const { container } = render(<App />);
  await userEvent.click(await screen.findByRole("button", { name: /Messages/ }));
  const row = await screen.findByRole("button", { name: /bobby, online/ });
  expect(row.querySelector(".online-dot")).not.toBeNull();
  await userEvent.click(row);
  expect(container.querySelector(".chat header .online-dot")).not.toBeNull();
  current = snapshot(ready, false, { conversations: [bobby] });
  events.changed();
  await waitFor(() => expect(container.querySelector(".online-dot")).toBeNull());
  expect(screen.queryByRole("button", { name: /online/ })).toBeNull();
});
