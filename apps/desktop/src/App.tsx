import { type FormEvent, useEffect, useId, useRef, useState } from "react";
import { DeviceOptions, Updates } from "./Device";
import logo from "./logo.png";
import { ThemePicker } from "./Theme";
import { AppLockSettings, LockScreen, RELOCK_AFTER_MS } from "./Lock";
import { MakeBackup, RestoreBackup } from "./Backup";
import { api, errorMessage, type Profile, type Session, type Snapshot } from "./api";
import { About } from "./About";
import { Avatar, Picture, PICTURES } from "./Avatar";
import { UpdateLog } from "./UpdateLog";
import { BluetoothHelp } from "./BluetoothHelp";
import { Decoded } from "./Decoded";
import { Emergency } from "./Emergency";
import { Faraway } from "./Faraway";
import { Field } from "./Field";
import { useScrollGlitch } from "./Effects";
import { Backdrop } from "./Astra";
import { Guide } from "./Guide";
import { Hud, useTearing } from "./Hud";
import { Icon } from "./Icon";
import { Messages } from "./Messages";
import { ROUTES } from "./routes";
import { Signal } from "./Signal";
import { Launch } from "./Launch";
import { ForceUpdate } from "./ForceUpdate";
import { useLiveRunner } from "./live";

const VIEWS = ["Dashboard", "Messages", "Emergency", "Console", "Settings"] as const;
type View = (typeof VIEWS)[number];

/** Windows keeps the app working while its window is open, even minimised. */
const ANDROID = /Android/.test(navigator.userAgent);
const LAN = { off: "Off", on: "On", failed: "Couldn't start" };
const INTERNET = {
  off: "Off",
  waiting: "On, waiting for the internet",
  on: "On",
  failed: "Couldn't start",
};
const BLUETOOTH = {
  off: "Off",
  on: "On",
  unsupported: "Not supported on this device",
  turned_off: "Turned off in this device's settings",
  not_allowed: "Needs permission in this device's settings",
  failed: "Couldn't start",
};

const KEY_PROBLEMS: Record<Extract<Session, { state: "identity_problem" }>["problem"], string> = {
  key_missing: "The private key file is missing from this device.",
  key_unreadable: "This device could not unlock the private key. This can happen after copying data from another account or device.",
  key_mismatch: "The private key does not match your saved profile.",
};

export function App() {
  const [snapshot, setSnapshot] = useState<Snapshot>();
  const [failure, setFailure] = useState<string>();
  const [online, setOnline] = useState(true);
  // Until the PIN is entered. Only matters while the app has a lock.
  const [locked, setLocked] = useState(true);
  const hasLock = snapshot ? snapshot.app_lock !== null : undefined;
  useEffect(() => {
    if (hasLock === false) setLocked(false);
  }, [hasLock]);
  useEffect(() => {
    let hiddenAt = 0;
    const onVisibility = () => {
      if (document.hidden) hiddenAt = Date.now();
      else if (hiddenAt && Date.now() - hiddenAt >= RELOCK_AFTER_MS) setLocked(true);
    };
    document.addEventListener("visibilitychange", onVisibility);
    return () => document.removeEventListener("visibilitychange", onVisibility);
  }, []);

  useEffect(() => {
    const refresh = () => api.load().then(setSnapshot, (code) => setFailure(errorMessage(code)));
    void refresh();
    // Many changes can arrive together. One refresh shows them all, and leaves
    // a slow phone time to handle the messages themselves.
    let timer: ReturnType<typeof setTimeout> | undefined;
    const listening = api.onChange(() => {
      timer ??= setTimeout(() => {
        timer = undefined;
        void refresh();
      }, 200);
    });
    return () => {
      clearTimeout(timer);
      void listening.then((stop) => stop());
    };
  }, []);

  useEffect(() => {
    document.documentElement.dataset.reducedMotion = String(snapshot?.reduced_motion ?? false);
  }, [snapshot?.reduced_motion]);

  if (failure) {
    return (
      <Notice title="FINAL-HOPE can't open your data">
        <p role="alert">{failure}</p>
      </Notice>
    );
  }
  if (!snapshot) return <p className="loading" role="status">Opening…</p>;
  if (snapshot.app_lock !== null && locked) {
    return (
      <LockScreen
        snapshot={snapshot}
        onUnlocked={(next) => {
          setLocked(false);
          setSnapshot(next);
        }}
      />
    );
  }

  const { session } = snapshot;
  if (session.state === "identity_problem") {
    return (
      <Notice title="Your identity can't be used">
        <p role="alert">{KEY_PROBLEMS[session.problem]}</p>
        <p>No new identity was made and nothing was deleted. Restore the original key file, then reopen the app.</p>
      </Notice>
    );
  }
  if (session.state === "needs_profile") {
    return (
      <Notice title="Choose a username">
        <p>
          Your identity is created and kept on this device. There is no account, phone number or email. Other people
          could pick the same name, so a name alone doesn't prove who someone is.
        </p>
        <UsernameForm
          action="Create identity"
          submit={async (username) => {
            const made = await api.createProfile(username);
            // A problem with the internet is shown on the Dashboard.
            return online ? api.setInternet(true).catch(() => made) : made;
          }}
          onDone={setSnapshot}
        />
        <label className="check online">
          <input type="checkbox" checked={online} onChange={(event) => setOnline(event.target.checked)} />
          Also connect over the internet, with Wi-Fi or mobile data
        </label>
        <p className="muted">
          Public servers then help your devices find each other. They see your internet address, but can't read your
          messages. You can change this at any time.
        </p>
        <RestoreBackup onDone={setSnapshot} />
      </Notice>
    );
  }
  return <Shell snapshot={snapshot} profile={session.profile} onChange={setSnapshot} />;
}

function Notice({ title, children }: { title: string; children: React.ReactNode }) {
  return (
    <main className="notice">
      <Field />
      <p className="brand"><img className="logo" src={logo} alt="" width="28" height="28" />FINAL-HOPE</p>
      <h1>{title}</h1>
      {children}
    </main>
  );
}

/** The same rules as the Rust core, so the problem shows while typing. Reserved names are checked on saving. */
export function usernameProblem(name: string): string | undefined {
  if (name === "") return undefined;
  if (!/^[A-Za-z0-9_]*$/.test(name)) return "username_invalid_character";
  if (!/^[A-Za-z]/.test(name)) return "username_must_start_with_letter";
  if (name.length > 24) return "username_too_long";
  if (name.endsWith("_") || name.includes("__")) return "username_bad_separator";
  if (name.length < 3) return "username_too_short";
  return undefined;
}

function UsernameForm(props: {
  action: string;
  initial?: string;
  submit: (username: string) => Promise<Snapshot>;
  onDone: (snapshot: Snapshot) => void;
}) {
  const id = useId();
  const [username, setUsername] = useState(props.initial ?? "");
  const [error, setError] = useState<string>();
  const [saved, setSaved] = useState(false);
  const [busy, setBusy] = useState(false);
  const problem = usernameProblem(username);

  async function onSubmit(event: FormEvent) {
    event.preventDefault();
    setBusy(true);
    setError(undefined);
    setSaved(false);
    try {
      const next = await props.submit(username);
      if (next.session.state === "ready") setUsername(next.session.profile.username);
      setSaved(true);
      props.onDone(next);
    } catch (code) {
      setError(errorMessage(code));
    } finally {
      setBusy(false);
    }
  }

  return (
    <form onSubmit={onSubmit}>
      <label htmlFor={id}>Username</label>
      <input
        id={id}
        value={username}
        onChange={(event) => {
          setUsername(event.target.value);
          setSaved(false);
        }}
        autoComplete="off"
        spellCheck={false}
        aria-invalid={Boolean(error || problem)}
        aria-describedby={`${id}-hint ${id}-error`}
      />
      <p id={`${id}-hint`} className="muted">
        3 to 24 letters, digits or underscores. Saved in lowercase. <span className="count">{username.length} of 24</span>
      </p>
      <p id={`${id}-error`} className="error" role="alert">{error ?? (problem && errorMessage(problem))}</p>
      <button type="submit" className="main" disabled={busy}>{props.action}</button>
      <span role="status" className="saved">{saved ? "Saved" : ""}</span>
    </form>
  );
}

/** The state of the connections in a few words, shown on every screen. */
function stateText({ lan, bluetooth, internet, nearby }: Snapshot): string {
  if (nearby.length > 0) return nearby.length === 1 ? "1 device linked" : `${nearby.length} devices linked`;
  if (lan === "on" || bluetooth === "on" || internet === "on") return "Looking for devices";
  return lan === "off" && bluetooth === "off" && internet === "off" ? "Not searching" : "Can't search";
}

/** Whether the desktop menu shows only its icons. Kept on this device. */
const NAV_KEY = "finalhope-nav";

function Shell(props: { snapshot: Snapshot; profile: Profile; onChange: (snapshot: Snapshot) => void }) {
  const [view, setView] = useState<View>("Dashboard");
  const [collapsed, setCollapsed] = useState(() => localStorage.getItem(NAV_KEY) === "collapsed");
  const [chat, setChat] = useState<string>();
  const { snapshot, profile } = props;
  const on = snapshot.lan === "on" || snapshot.bluetooth === "on" || snapshot.internet === "on";
  const still = snapshot.reduced_motion || matchMedia("(prefers-reduced-motion: reduce)").matches;
  useTearing(still);
  useScrollGlitch(still);
  useLiveRunner();
  const unread = [...snapshot.conversations, ...snapshot.groups].reduce((sum, { unread }) => sum + unread, 0);
  const openChat = (id: string) => {
    setView("Messages");
    setChat(id);
  };
  return (
    <div className="shell">
      <Launch still={still} />
      <ForceUpdate version={snapshot.version} emergency={view === "Emergency"} openEmergency={() => setView("Emergency")} />
      <Backdrop still={still} />
      <Field still={still} own={false} />
      <nav aria-label="Main" data-collapsed={collapsed || undefined} style={{ "--at": VIEWS.indexOf(view) } as React.CSSProperties}>
        <p className="brand"><img className="logo" src={logo} alt="" width="28" height="28" /><span className="brand-name">FINAL-HOPE</span></p>
        {VIEWS.map((name) => (
          <button key={name} aria-current={view === name ? "page" : undefined} onClick={() => setView(name)}>
            <Icon name={name} />
            <span>{name}</span>
            {name === "Messages" && unread > 0 && <span className="badge" aria-label={`${unread} unread`}>{unread}</span>}
          </button>
        ))}
        <p className="muted version">v{snapshot.version}</p>
        <button
          type="button"
          className="collapse"
          aria-expanded={!collapsed}
          aria-label={collapsed ? "Expand the menu" : "Collapse the menu"}
          onClick={() => {
            localStorage.setItem(NAV_KEY, collapsed ? "open" : "collapsed");
            setCollapsed(!collapsed);
          }}
        >
          <svg viewBox="0 0 24 24" width="16" height="16" aria-hidden="true" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round">
            <path d="M4 5v14" />
            <path d={collapsed ? "M10 8l4 4-4 4M14 12H20" : "M14 8l-4 4 4 4M10 12H20"} />
          </svg>
          <span>Collapse</span>
        </button>
      </nav>
      <main data-view={view} key={view}>
        <div className="topline">
          <Hud snapshot={snapshot} />
          <UpdateLog version={snapshot.version} />
        </div>
        {snapshot.unread_alerts > 0 && view !== "Emergency" && (
          <div className="warning incoming" role="alert">
            <p>Emergency alert from a contact</p>
            <button onClick={() => setView("Emergency")}>Show alert</button>
          </div>
        )}
        <div className="title">
          <Decoded text={view} still={still} />
          <p className="state" data-on={on}>{stateText(snapshot)}</p>
        </div>
        {view === "Dashboard" && <Dashboard profile={profile} snapshot={snapshot} onChange={props.onChange} openChat={openChat} />}
        {view === "Messages" && <Messages snapshot={snapshot} chat={chat} setChat={setChat} onChange={props.onChange} />}
        {view === "Emergency" && <Emergency snapshot={snapshot} onChange={props.onChange} />}
        {view === "Console" && <Console />}
        {view === "Settings" && <Settings {...props} />}
      </main>
    </div>
  );
}

function Dashboard(props: {
  profile: Profile;
  snapshot: Snapshot;
  onChange: (snapshot: Snapshot) => void;
  openChat: (id: string) => void;
}) {
  const { profile, snapshot } = props;
  const [error, setError] = useState<string>();
  const [address, setAddress] = useState("");
  const [guide, setGuide] = useState(false);
  const run = (change: Promise<Snapshot>) => {
    setError(undefined);
    return change.then(props.onChange, (code) => setError(errorMessage(code)));
  };
  // A connection with a problem is still switched on, and starts when it can.
  const lan = snapshot.lan !== "off";
  const bluetooth = snapshot.bluetooth !== "off";
  const internet = snapshot.internet !== "off";
  return (
    <div className="dashboard">
      {guide ? (
        <Guide close={() => setGuide(false)} />
      ) : (
        snapshot.conversations.length === 0 && (
          <section className="guide">
            <p>New here? A short guide explains how to find people and what the app can and can't do.</p>
            <button onClick={() => setGuide(true)}>Show the guide</button>
          </section>
        )
      )}
      <section className="me" aria-labelledby="identity">
        <Signal
          name={profile.username}
          on={snapshot.lan === "on" || snapshot.bluetooth === "on" || snapshot.internet === "on"}
          nearby={snapshot.nearby}
          still={snapshot.reduced_motion || matchMedia("(prefers-reduced-motion: reduce)").matches}
        />
        <h2 id="identity">Your identity</h2>
        {snapshot.picture > 0 && <Avatar id={profile.short_code} name={profile.username} picture={snapshot.picture} live large />}
        <dl>
          <dt>Username</dt>
          <dd>{profile.username}</dd>
          <dt>Short code</dt>
          <dd className="mono">{profile.short_code}</dd>
          <dt>Created</dt>
          <dd>{new Date(profile.created_at_ms).toLocaleString()}</dd>
          <dt>Waiting to be sent</dt>
          <dd>{snapshot.waiting === 0 ? "Nothing" : snapshot.waiting === 1 ? "1 message" : `${snapshot.waiting} messages`}</dd>
        </dl>
      </section>
      <section aria-labelledby="connections">
        <h2 id="connections">Connections</h2>
        <div className="links">
          <div className="link" data-state={snapshot.internet}>
            <Icon name="internet" />
            <div>
              <h3>Internet</h3>
              <p>{INTERNET[snapshot.internet]}</p>
            </div>
            <button onClick={() => void run(api.setInternet(!internet))}>
              {internet ? "Turn off internet" : "Turn on internet"}
            </button>
          </div>
          <div className="link" data-state={snapshot.lan}>
            <Icon name="wifi" />
            <div>
              <h3>Local Wi-Fi</h3>
              <p>{LAN[snapshot.lan]}</p>
            </div>
            <button onClick={() => void run(api.setLan(!lan))}>
              {lan ? "Turn off local Wi-Fi" : "Turn on local Wi-Fi"}
            </button>
          </div>
          <div className="link" data-state={snapshot.bluetooth}>
            <Icon name="bluetooth" />
            <div>
              <h3>Bluetooth</h3>
              <p>{BLUETOOTH[snapshot.bluetooth]}</p>
            </div>
            <button onClick={() => void run(api.setBluetooth(!bluetooth))}>
              {bluetooth ? "Turn off Bluetooth" : "Turn on Bluetooth"}
            </button>
          </div>
        </div>
        <BluetoothHelp state={snapshot.bluetooth} />
        <p>
          {lan || bluetooth || internet
            ? "Devices that connect to this one can see your username and public key."
            : "Turn on Wi-Fi or Bluetooth to find people nearby, or the internet to reach contacts anywhere."}
        </p>
        {internet && (
          <p className="muted">
            Over Wi-Fi or mobile data, public servers help to find your contacts. They see your internet address, but
            can't read messages. Contacts can see your internet address too. Files use your data allowance.
          </p>
        )}
        <p className="error" role="alert">{error}</p>
      </section>
      {internet && <Faraway snapshot={snapshot} onChange={props.onChange} />}
      {(lan || bluetooth || internet) && (
        <section aria-labelledby="nearby">
          <h2 id="nearby">Connected now</h2>
          {snapshot.nearby.length === 0 && (
            <p className="muted">Nobody yet. Open FINAL-HOPE on the other device and turn on the same connection there.</p>
          )}
          <ul className="people">
            {snapshot.nearby.map((person) => {
              const known = snapshot.conversations.find(({ id }) => id === person.id);
              return (
                <li key={person.id}>
                  <Avatar id={person.id} name={person.username} online />
                  <span>
                    {person.username} <span className="mono muted">{person.short_code}</span>{" "}
                    <span className="muted">over {ROUTES[person.route]}</span>
                  </span>
                  {known?.relationship === "added" ? (
                    <button className="main" onClick={() => props.openChat(person.id)}>Message</button>
                  ) : (
                    <button className="main" onClick={() => void run(api.addContact(person.id)).then(() => props.openChat(person.id))}>
                      Add {person.username}
                    </button>
                  )}
                </li>
              );
            })}
          </ul>
          {snapshot.lan === "on" && (
            <details>
              <summary>Connect by address</summary>
              <form
                onSubmit={(event) => {
                  event.preventDefault();
                  void run(api.connectTo(address));
                }}
              >
                <label htmlFor="address">Address and port of the other device</label>
                <input
                  id="address"
                  value={address}
                  onChange={(event) => setAddress(event.target.value)}
                  autoComplete="off"
                  spellCheck={false}
                />
                <button type="submit">Connect</button>
              </form>
            </details>
          )}
        </section>
      )}
    </div>
  );
}

type Line = { kind: "input" | "text" | "rejected"; text: string };

/** The most useful ones, for people who don't want to type. */
const COMMANDS = ["status", "peers", "routes", "queue", "privacy", "diagnostics", "clear"];

function Console() {
  const [lines, setLines] = useState<Line[]>([{ kind: "text", text: "Type help to see the commands." }]);
  const [input, setInput] = useState("");
  // A report to copy, shown in full first. It holds counts and states, no names or keys.
  const [report, setReport] = useState<string>();
  const [copied, setCopied] = useState(false);
  const end = useRef<HTMLDivElement>(null);

  useEffect(() => {
    // Newer WebView2 returns a promise here, which React must not receive.
    void end.current?.scrollIntoView?.({ block: "nearest" });
  }, [lines]);

  const add = (...more: Line[]) => setLines((old) => [...old, ...more].slice(-200));

  async function run(command: string) {
    add({ kind: "input", text: command });
    const exporting = command.trim().toLowerCase() === "diagnostics export";
    setReport(undefined);
    setCopied(false);
    try {
      const output = await api.runConsole(exporting ? "diagnostics" : command);
      if (output.kind === "clear") setLines([]);
      else add(output);
      if (exporting && output.kind === "text") setReport(output.text);
    } catch (code) {
      add({ kind: "rejected", text: errorMessage(code) });
    }
  }

  return (
    <section className="console" aria-label="Diagnostic console">
      <div className="output mono" role="log" tabIndex={0} aria-label="Console output">
        {lines.map((line, index) => (
          <pre key={index} className={line.kind}>{line.kind === "input" ? `> ${line.text}` : line.text}</pre>
        ))}
        <div ref={end} />
      </div>
      {report && (
        <div className="actions" role="group" aria-label="Diagnostics report">
          <span className="muted">This is the whole report. It has no names, messages or keys.</span>
          <button
            onClick={() => void navigator.clipboard.writeText(report).then(() => setCopied(true), () => setCopied(false))}
          >
            Copy this report
          </button>
          <span role="status">{copied ? "Copied" : ""}</span>
        </div>
      )}
      <div className="actions" aria-label="Commands" role="group">
        {COMMANDS.map((command) => (
          <button key={command} className="mono" onClick={() => void run(command)}>{command}</button>
        ))}
      </div>
      <form
        onSubmit={(event) => {
          event.preventDefault();
          const command = input.trim();
          if (!command) return;
          setInput("");
          void run(command);
        }}
      >
        <input
          className="mono"
          aria-label="Command"
          value={input}
          onChange={(event) => setInput(event.target.value)}
          maxLength={128}
          autoComplete="off"
          spellCheck={false}
        />
        <button type="submit">Run</button>
      </form>
    </section>
  );
}

const KEEP: Record<number, string> = { 0: "For ever", 7: "7 days", 30: "30 days", 90: "90 days", 365: "1 year" };

function Settings(props: { snapshot: Snapshot; profile: Profile; onChange: (snapshot: Snapshot) => void }) {
  const [error, setError] = useState<string>();
  const [asked, setAsked] = useState<number>();
  const [guide, setGuide] = useState(false);
  const keep = (days: number) => {
    setAsked(undefined);
    api.setKeepDays(days).then(props.onChange, (code) => setError(errorMessage(code)));
  };
  return (
    <div className="settings">
      <section aria-labelledby="name">
        <h2 id="name">Change your name</h2>
        <p>Changing your name keeps the same identity and short code.</p>
        <UsernameForm
          action="Save name"
          initial={props.profile.username}
          submit={api.rename}
          onDone={props.onChange}
        />
      </section>
      <section aria-labelledby="display">
        <h2 id="display">Display</h2>
        <label className="check">
          <input
            type="checkbox"
            checked={props.snapshot.reduced_motion}
            onChange={(event) => {
              setError(undefined);
              api
                .setReducedMotion(event.target.checked)
                .then(props.onChange, (code) => setError(errorMessage(code)));
            }}
          />
          Reduce motion
        </label>
        <p className="error" role="alert">{error}</p>
      </section>
      <section aria-labelledby="relay">
        <h2 id="relay">Carry messages</h2>
        <label className="check">
          <input
            type="checkbox"
            checked={props.snapshot.relay}
            onChange={(event) => {
              setError(undefined);
              api
                .setRelay(event.target.checked)
                .then(props.onChange, (code) => setError(errorMessage(code)));
            }}
          />
          Carry messages between my contacts
        </label>
        <p className="muted">
          When two of your contacts can't reach each other, this device passes their messages on. Your contacts who
          turn this on do the same for you, through up to three devices in a row. Whoever carries a message can't read it, but can see who it is from and
          who it is for. Turning this off deletes the messages you are carrying.
        </p>
        {props.snapshot.relay && <p>Messages waiting here for others: {props.snapshot.carried}</p>}
      </section>
      <section aria-labelledby="typing">
        <h2 id="typing">Typing</h2>
        <label className="check">
          <input
            type="checkbox"
            checked={props.snapshot.shows_typing}
            onChange={(event) => {
              setError(undefined);
              api
                .setShowsTyping(event.target.checked)
                .then(props.onChange, (code) => setError(errorMessage(code)));
            }}
          />
          Show contacts when I'm typing
        </label>
        <p className="muted">
          Only the contact or group you are writing to sees it, and only while your devices are connected to each other. What you
          type is not sent before you press Send.
        </p>
      </section>
      <section aria-labelledby="note-detail">
        <h2 id="note-detail">Notifications</h2>
        <div className="choices" role="radiogroup" aria-label="What notifications show">
          {(
            [
              ["none", 'Only "New message"', "Nobody who sees your screen learns who wrote or what."],
              ["name", "Who sent it", "For example: bobby."],
              ["all", "Who sent it and what it says", "The start of the message, or that it is a file or a place."],
            ] as const
          ).map(([detail, label, about]) => (
            <label key={detail} className="check">
              <input
                type="radio"
                name="note-detail"
                checked={props.snapshot.notification_detail === detail}
                onChange={() => {
                  setError(undefined);
                  api.setNotificationDetail(detail).then(props.onChange, (code) => setError(errorMessage(code)));
                }}
              />
              <span>
                {label}
                <span className="muted"> · {about}</span>
              </span>
            </label>
          ))}
        </div>
        <p className="muted">
          A locked phone still shows only "New message", unless the phone's own settings allow more. Muted chats don't
          notify at all.
        </p>
      </section>
      <section aria-labelledby="picture">
        <h2 id="picture">Profile picture</h2>
        <div className="pictures" role="radiogroup" aria-labelledby="picture">
          {[0, ...PICTURES.map((_, index) => index + 1)].map((number) => (
            <label key={number} className="picture-choice">
              <input
                type="radio"
                name="picture"
                checked={props.snapshot.picture === number}
                onChange={() => {
                  setError(undefined);
                  api.setPicture(number).then(props.onChange, (code) => setError(errorMessage(code)));
                }}
              />
              {number === 0 ? (
                <span className="avatar none" aria-hidden="true" />
              ) : (
                <Picture picture={number} live={props.snapshot.picture === number} />
              )}
              <span>{number === 0 ? "None" : PICTURES[number - 1]}</span>
            </label>
          ))}
        </div>
        <p className="muted">
          Your picture loops on your Dashboard and in your contacts' chats with you. Only its number is sent: the pictures
          come with the app. Contacts see a change the next time their device connects to yours.
        </p>
      </section>
      <section aria-labelledby="findable">
        <h2 id="findable">Finding you by username</h2>
        <label className="check">
          <input
            type="checkbox"
            checked={props.snapshot.findable_by_name}
            onChange={(event) => {
              setError(undefined);
              api.setFindableByName(event.target.checked).then(props.onChange, (code) => setError(errorMessage(code)));
            }}
          />
          Let people find me by my username
        </label>
        <p className="muted">
          Your code is then kept on a public lookup server under your username, so people far away can add you without
          asking for your code. A username isn't proof: anyone who knows yours could replace that entry with their own
          device and pretend to be you to people who search for it. They still couldn't read your messages, and the safety
          numbers under Verify would show the difference. Turning this off empties the entry.
        </p>
      </section>
      <AppLockSettings snapshot={props.snapshot} onChange={props.onChange} />
      <section aria-labelledby="last-seen">
        <h2 id="last-seen">Last seen</h2>
        <label className="check">
          <input
            type="checkbox"
            checked={props.snapshot.shows_last_seen}
            onChange={(event) => {
              setError(undefined);
              api.setShowsLastSeen(event.target.checked).then(props.onChange, (code) => setError(errorMessage(code)));
            }}
          />
          Let contacts see when I was last connected
        </label>
        <p className="muted">
          A contact's device notes when it was last connected to yours, and shows it when they tap your name. If you turn this
          off, contacts see "Hidden", and you won't see their last seen either. They learn it when your devices next connect.
        </p>
      </section>
      <section aria-labelledby="auto-download">
        <h2 id="auto-download">Downloads</h2>
        <label className="check">
          <input
            type="checkbox"
            checked={props.snapshot.auto_download}
            onChange={(event) => {
              setError(undefined);
              api.setAutoDownload(event.target.checked).then(props.onChange, (code) => setError(errorMessage(code)));
            }}
          />
          Get voice notes and pictures from contacts without asking
        </label>
        <p className="muted">
          Up to 5 MB each, only from people you added. Other files, and anything that can run a program, still wait for you to
          accept them.
        </p>
      </section>
      <section aria-labelledby="seen">
        <h2 id="seen">Seen</h2>
        <label className="check">
          <input
            type="checkbox"
            checked={props.snapshot.shows_seen}
            onChange={(event) => {
              setError(undefined);
              api
                .setShowsSeen(event.target.checked)
                .then(props.onChange, (code) => setError(errorMessage(code)));
            }}
          />
          Tell contacts when I've seen their messages
        </label>
        <p className="muted">
          When you open a chat, the other person sees "Seen" and the time under their messages. Turning this off stops it
          from now on. Groups don't show it.
        </p>
      </section>
      <section aria-labelledby="backup">
        <h2 id="backup">Backup</h2>
        <MakeBackup />
      </section>
      <section aria-labelledby="keep">
        <h2 id="keep">Old messages</h2>
        <label htmlFor="keep-days">Keep messages on this device</label>
        <select
          id="keep-days"
          value={asked ?? props.snapshot.keep_days}
          onChange={(event) => {
            setError(undefined);
            const days = Number(event.target.value);
            if (days === 0) keep(0);
            else setAsked(days);
          }}
        >
          {Object.entries(KEEP).map(([days, text]) => <option key={days} value={days}>{text}</option>)}
        </select>
        {asked !== undefined && (
          <div role="alert">
            <p>
              Delete messages and files older than {KEEP[asked]} from this device now, and from now on? This can't be
              undone. Files you saved in Downloads stay.
            </p>
            <div className="actions">
              <button onClick={() => keep(asked)}>Delete older messages</button>
              <button onClick={() => setAsked(undefined)}>Don't change</button>
            </div>
          </div>
        )}
        <p className="muted">
          Unread messages and those still on their way are never deleted by this. Others keep their own copies.
        </p>
      </section>
      {ANDROID && (
        <section aria-labelledby="background">
          <h2 id="background">Keep running in the background</h2>
          <label className="check">
            <input
              type="checkbox"
              checked={props.snapshot.background}
              onChange={(event) => {
                setError(undefined);
                api
                  .setBackground(event.target.checked)
                  .then(props.onChange, (code) => setError(errorMessage(code)));
              }}
            />
            Stay connected after the app is closed or swiped away
          </label>
          <p className="muted">
            Shows a permanent notification and uses more battery. Also lift the battery limits below, or your phone may still
            stop the app.
          </p>
        </section>
      )}
      <ThemePicker />
      <DeviceOptions />
      <Updates version={props.snapshot.version} />
      {guide ? (
        <Guide close={() => setGuide(false)} />
      ) : (
        <section aria-labelledby="help">
          <h2 id="help">Help</h2>
          <button onClick={() => setGuide(true)}>Show the guide</button>
        </section>
      )}
      <About version={props.snapshot.version} />
    </div>
  );
}
