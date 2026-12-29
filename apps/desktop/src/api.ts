import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

export type Profile = { username: string; short_code: string; created_at_ms: number };

export type Session =
  | { state: "needs_profile" }
  | { state: "ready"; profile: Profile }
  | { state: "identity_problem"; problem: "key_missing" | "key_unreadable" | "key_mismatch" };

export type Nearby = { id: string; username: string; short_code: string; route: "bluetooth" | "internet" | "lan"; typing: boolean; typing_in: string | null };

export type Conversation = {
  id: string;
  username: string;
  short_code: string;
  relationship: "added" | "request" | "blocked";
  verified: boolean;
  safety_number: string;
  name_conflict: boolean;
  unread: number;
  /** Alerts still make a notification. */
  muted: boolean;
  /** The animated picture they chose, 0 for none. They send it when they connect. */
  picture: number;
  last_text: string | null;
  last_alert: AlertKind | null;
  last_place: boolean;
  /** The last message is a file, and `last_text` is its name. */
  last_file: boolean;
  last_at_ms: number | null;
};

export type Message = { id: string; outgoing: boolean; text: string; created_at_ms: number; state: string; alert: AlertKind | null; place: Place | null; file: FileInfo | null; reply?: Quote | null; seen_at_ms?: number | null };

export type NoteDetail = "none" | "name" | "all";

/** The message a reply answers. `text` is empty when that message is gone. */
export type Quote = { id: string; outgoing: boolean; text: string };

/** A file that a message offers. The text of that message is its name. */
export type FileInfo = {
  size: number;
  state: string;
  done: number;
  warning: "program" | "mismatch" | null;
  needs_wifi: boolean;
};

/** Files with all contacts, newest first. */
export type FileList = { used: number; limit: number; files: { contact: string; chat: string; username: string; message: Message }[] };

/** Where someone says they were at one moment. `accuracy_m` is null if it was typed in. */
export type Place = {
  latitude: number;
  longitude: number;
  accuracy_m: number | null;
  taken_at_ms: number;
  /** Set on every update of a live location. */
  live_session?: string | null;
  live_until_ms?: number | null;
  live_first?: boolean;
};

export type AlertKind = "help" | "medical" | "safe" | "supplies" | "danger";

/** One alert to, or from, one contact. */
export type AlertNote = {
  contact: string;
  username: string;
  verified: boolean;
  outgoing: boolean;
  alert: AlertKind;
  text: string;
  sent_at_ms: number;
  received_at_ms: number;
  state: string;
};

/** What is known about a contact on this device. */
export type ContactInfo = {
  first_met_ms: number;
  /** When this device was last connected to them; null if never, or hidden. */
  last_seen_ms: number | null;
  last_seen_hidden: boolean;
  sent: number;
  received: number;
  files_sent: number;
  files_received: number;
  voice_sent: number;
  voice_received: number;
};

export type GroupMember = {
  id: string;
  username: string;
  joined: boolean;
  owner: boolean;
  ourselves: boolean;
  short_code: string;
  picture: number;
  contact: boolean;
};

export type Group = {
  id: string;
  name: string;
  status: "invited" | "joining" | "member" | "left" | "removed";
  owned: boolean;
  owner: string;
  members: GroupMember[];
  unread: number;
  muted: boolean;
  last_text: string | null;
  last_at_ms: number;
};

/** `copies` has one entry for each person a sent message went to. */
export type GroupMessage = {
  id: string;
  outgoing: boolean;
  /** Who wrote it. */
  contact: string;
  username: string;
  text: string;
  created_at_ms: number;
  file: FileInfo | null;
  copies: { username: string; state: string; file: string | null }[];
};

/** What the person can do so that the phone finds others over Bluetooth. */
export type BluetoothNeed = "allow" | "turn_on" | "allow_location" | "turn_on_location";

export type Snapshot = {
  version: string;
  session: Session;
  reduced_motion: boolean;
  background: boolean;
  /** Carry messages for contacts, and let contacts carry ours. */
  relay: boolean;
  /** Let contacts see when we are writing to them. */
  shows_typing: boolean;
  /** Contacts are told when their messages were seen here. */
  shows_seen: boolean;
  /** Contacts may see when this device was last connected to them. */
  shows_last_seen: boolean;
  /** Voice notes and pictures up to 5 MB from contacts arrive without a tap. */
  auto_download: boolean;
  /** What notifications show: only that a message came, also who sent it, or also what it says. */
  notification_detail: NoteDetail;
  /** Others may find this person by username over the internet. Off unless chosen. */
  findable_by_name: boolean;
  /** The animated picture chosen, 1 to 10; 0 is none. */
  picture: number;
  /** The number of digits of the app lock's PIN, if the app is locked with one. */
  app_lock: 4 | 6 | null;
  /** After too many wrong PINs: when the next try may come. 0 means now. */
  app_lock_retry_at_ms: number;
  /** Our messages that were not delivered yet. */
  waiting: number;
  /** Days that messages are kept on this device, or 0 for ever. */
  keep_days: number;
  carried: number;
  unread_alerts: number;
  lan: "off" | "on" | "failed";
  bluetooth: "off" | "on" | "unsupported" | "turned_off" | "not_allowed" | "failed";
  /** `waiting`: turned on, but without a connection to the internet now. */
  internet: "off" | "waiting" | "on" | "failed";
  /** What others enter to add this person over the internet. */
  code: string | null;
  /** People whose code was entered, but who were never connected yet. */
  expected: { id: string; short_code: string }[];
  nearby: Nearby[];
  conversations: Conversation[];
  groups: Group[];
};

/** A message that a search found. `chat` is a contact or a group. */
export type Found = { chat: string; message: string; outgoing: boolean; text: string; created_at_ms: number };

export type ConsoleOutput = { kind: "text" | "rejected"; text: string } | { kind: "clear" };

/** Choices that belong to this device. `null`: not on this system. */
export type SystemOptions = {
  notifications: boolean | null;
  unrestricted: boolean | null;
  starts_with_windows: boolean | null;
  stays_in_tray: boolean | null;
  checks_updates: boolean | null;
};

export type UpdateFile = { name: string; url: string; size: number; sha256: string };
export type Update = { version: string; newer: boolean; page: string; file: UpdateFile | null; notes?: string };

export const api = {
  load: () => invoke<Snapshot>("load"),
  createProfile: (username: string) => invoke<Snapshot>("create_profile", { username }),
  rename: (username: string) => invoke<Snapshot>("rename", { username }),
  setReducedMotion: (enabled: boolean) => invoke<Snapshot>("set_reduced_motion", { enabled }),
  setBackground: (enabled: boolean) => invoke<Snapshot>("set_background", { enabled }),
  setShowsTyping: (enabled: boolean) => invoke<Snapshot>("set_shows_typing", { enabled }),
  setShowsSeen: (enabled: boolean) => invoke<Snapshot>("set_shows_seen", { enabled }),
  setNotificationDetail: (detail: NoteDetail) => invoke<Snapshot>("set_notification_detail", { detail }),
  unlockApp: (pin: string) => invoke<Snapshot>("unlock_app", { pin }),
  setAppLock: (current: string | null, pin: string | null) => invoke<Snapshot>("set_app_lock", { current, pin }),
  setKeepDays: (days: number) => invoke<Snapshot>("set_keep_days", { days }),
  typing: (id: string, now: boolean) => invoke<void>("typing", { id, now }),
  setRelay: (enabled: boolean) => invoke<Snapshot>("set_relay", { enabled }),
  setLan: (enabled: boolean) => invoke<Snapshot>("set_lan", { enabled }),
  setBluetooth: (enabled: boolean) => invoke<Snapshot>("set_bluetooth", { enabled }),
  bluetoothNeeds: () => invoke<BluetoothNeed | null>("bluetooth_needs"),
  fixBluetooth: () => invoke<void>("fix_bluetooth"),
  systemOptions: () => invoke<SystemOptions>("system_options"),
  openSystem: (which: "notifications" | "battery") => invoke<void>("open_system", { which }),
  setStartsWithWindows: (enabled: boolean) => invoke<void>("set_starts_with_windows", { enabled }),
  setStaysInTray: (enabled: boolean) => invoke<void>("set_stays_in_tray", { enabled }),
  setChecksUpdates: (enabled: boolean) => invoke<void>("set_checks_updates", { enabled }),
  checkUpdate: () => invoke<Update>("check_update"),
  shareText: (text: string) => invoke<void>("share_text", { text }),
  /** The app checks with GitHub again itself; the page only asks. */
  installUpdate: () => invoke<void>("install_update"),
  setInternet: (enabled: boolean) => invoke<Snapshot>("set_internet", { enabled }),
  addByCode: (code: string) => invoke<Snapshot>("add_by_code", { code }),
  setShowsLastSeen: (shown: boolean) => invoke<Snapshot>("set_shows_last_seen", { shown }),
  setAutoDownload: (enabled: boolean) => invoke<Snapshot>("set_auto_download", { enabled }),
  contactInfo: (id: string) => invoke<ContactInfo>("contact_info", { id }),
  setPicture: (picture: number) => invoke<Snapshot>("set_picture", { picture }),
  setFindableByName: (enabled: boolean) => invoke<Snapshot>("set_findable_by_name", { enabled }),
  /** The code someone made findable under this username. Can take up to 15 seconds. */
  findByName: (name: string) => invoke<string>("find_by_name", { name }),
  stopExpecting: (id: string) => invoke<Snapshot>("stop_expecting", { id }),
  connectTo: (address: string) => invoke<Snapshot>("connect_to", { address }),
  addContact: (id: string) => invoke<Snapshot>("add_contact", { id }),
  blockContact: (id: string) => invoke<Snapshot>("block_contact", { id }),
  setVerified: (id: string, verified: boolean) => invoke<Snapshot>("set_verified", { id, verified }),
  messages: (id: string, limit: number) => invoke<Message[]>("messages", { id, limit }),
  search: (words: string) => invoke<Found[]>("search", { words }),
  setMuted: (id: string, muted: boolean) => invoke<Snapshot>("set_muted", { id, muted }),
  sendText: (id: string, text: string) => invoke<void>("send_text", { id, text }),
  sendReply: (id: string, text: string, replyTo: string) => invoke<void>("send_reply", { id, text, replyTo }),
  deleteMessages: (id: string) => invoke<Snapshot>("delete_messages", { id }),
  deleteMessage: (chat: string, message: string, outgoing: boolean) =>
    invoke<Snapshot>("delete_message", { chat, message, outgoing }),
  files: () => invoke<FileList>("files"),
  /** The media type, and the content in base64. */
  picture: (id: string, message: string) => invoke<[string, string]>("picture", { id, message }),
  beginFile: (id: string, name: string, size: number) => invoke<number>("begin_file", { id, name, size }),
  addFilePart: (token: number, part: string) => invoke<void>("add_file_part", { token, part }),
  finishFile: (token: number) => invoke<void>("finish_file", { token }),
  dropFile: (token: number) => invoke<void>("drop_file", { token }),
  answerFile: (id: string, message: string, outgoing: boolean, answer: "accept" | "pause" | "stop") =>
    invoke<Snapshot>("answer_file", { id, message, outgoing, answer }),
  saveFile: (id: string, message: string) => invoke<string>("save_file", { id, message }),
  findPlace: () => invoke<Place>("find_place"),
  sendPlace: (id: string, place: Place) => invoke<void>("send_place", { id, place }),
  sendAlert: (alert: AlertKind, text: string) => invoke<Snapshot>("send_alert", { alert, text }),
  alerts: () => invoke<AlertNote[]>("alerts"),
  createGroup: (name: string, people: string[]) => invoke<string>("create_group", { name, people }),
  inviteToGroup: (group: string, id: string) => invoke<Snapshot>("invite_to_group", { group, id }),
  removeFromGroup: (group: string, id: string) => invoke<Snapshot>("remove_from_group", { group, id }),
  answerGroup: (group: string, join: boolean) => invoke<Snapshot>("answer_group", { group, join }),
  groupMessages: (group: string, limit: number) => invoke<GroupMessage[]>("group_messages", { group, limit }),
  sendGroupText: (group: string, text: string) => invoke<void>("send_group_text", { group, text }),
  onChange: (callback: () => void) => listen("changed", callback),
  runConsole: (input: string) => invoke<ConsoleOutput>("run_console", { input }),
  exportBackup: (passphrase: string) => invoke<string>("export_backup", { passphrase }),
  restoreBackup: (file: string, passphrase: string) => invoke<Snapshot>("restore_backup", { file, passphrase }),
};

const MESSAGES: Record<string, string> = {
  username_empty: "Enter a username.",
  username_too_short: "Use at least 3 characters.",
  username_too_long: "Use 24 characters or fewer.",
  username_invalid_character: "Use only English letters, digits and underscores.",
  username_must_start_with_letter: "Start with a letter.",
  username_bad_separator: "Don't repeat underscores or end with one.",
  username_reserved: "That name is reserved. Choose another one.",
  backup_passphrase_short: "Use a passphrase of at least 12 characters.",
  update_unavailable: "GitHub could not be reached. Check the internet connection and try again.",
  update_damaged: "The download did not match the published file, so it was not installed. Try again later.",
  backup_wrong: "The passphrase is wrong, or the backup was changed. Nothing was restored.",
  backup_damaged: "This backup is damaged. Nothing was restored.",
  backup_not_one: "This is not a FINAL-HOPE backup.",
  backup_newer: "This backup was made by a newer version of FINAL-HOPE. Update the app first.",
  secure_random_unavailable: "This device could not provide secure random data. Restart it and try again.",
  identity_unavailable: "Your identity key could not be saved or opened. Nothing was replaced.",
  storage_newer: "This data was made by a newer version of FINAL-HOPE. Install that version to open it.",
  storage_damaged: "The local database is damaged. It has been left as it is.",
  storage_unavailable: "The local database could not be opened. Check free disk space and folder access.",
  encryption_failed: "The message could not be encrypted or opened.",
  text_empty: "Write a message first.",
  text_too_long: "That message is too long. The limit is 4,000 characters.",
  alert_no_contacts: "You have no contacts yet, so nobody would get this alert.",
  alert_too_soon: "You sent an alert a moment ago. Wait 30 seconds before the next one.",
  place_invalid: "That isn't a place. Latitude goes from -90 to 90 and longitude from -180 to 180.",
  place_denied: "The app may not use your location. You can allow it in the phone's settings, or type the coordinates.",
  place_off: "Location is turned off in the phone's settings. Turn it on there, or type the coordinates.",
  place_not_found: "No GPS position was found. It works best outdoors. You can also type the coordinates.",
  place_unavailable: "This device can't find its own position. Type the coordinates.",
  file_empty: "That file is empty.",
  file_too_large: "That file is too large. The limit is 100 MB.",
  file_changed: "The file changed while it was being read. Choose it again.",
  file_unavailable: "That file can't be used now.",
  not_showable: "This file can't be shown here. You can still save it.",
  files_full: "Files already use 1 GB in FINAL-HOPE. Delete messages with files you no longer need.",
  no_space: "There isn't enough free space on this device.",
  group_unknown: "That group isn't on this device.",
  message_unknown: "That message isn't in this chat any more.",
  pin_invalid: "A PIN has 4 or 6 digits, and only digits.",
  pin_wrong: "That isn't the PIN.",
  pin_wait: "Too many wrong PINs. Wait a moment, then try again.",
  group_name_invalid: "Give the group a name of 1 to 40 ordinary characters.",
  group_full: "There is no room for more. A group can have 32 people.",
  group_empty: "Nobody else has joined this group yet.",
  not_allowed: "You can't do that in this group now.",
  contact_unknown: "That person isn't in your contacts.",
  contact_blocked: "You have blocked this person.",
  lan_unavailable: "Turn on local Wi-Fi first.",
  address_invalid: "Enter a local address with a port, such as 192.168.1.6:40000.",
  address_no_answer: "Nothing answered at that address.",
  code_invalid: "That isn't a complete FINAL-HOPE code. Copy the whole code, which starts with FH.",
  code_own: "That is your own code. Enter the other person's code.",
  picture_unknown: "That picture is not in this version of the app.",
  name_not_found: "Nobody can be found by that username. They may not have allowed it, or their device has not been online since.",
  internet_off: "Turn on the internet connection first.",
  lookup_failed: "The lookup server didn't answer. Check the internet connection and try again.",
  profile_exists: "This device already has a profile.",
};

export function errorMessage(code: unknown): string {
  return (typeof code === "string" && MESSAGES[code]) || "Something went wrong. Nothing was changed.";
}
