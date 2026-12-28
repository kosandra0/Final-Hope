import { useEffect, useRef, useState } from "react";
import { mayBeShown, Preview, Received } from "./Picture";
import { FilePick } from "./FilePick";
import { api, errorMessage, type Message, type Nearby, type Snapshot } from "./api";

/** A whole number of the pieces that files are stored in. */
const PART_BYTES = 1024 * 1024;
const ANDROID = /Android/.test(navigator.userAgent);

export function sizeText(bytes: number): string {
  if (bytes < 1000) return `${bytes} bytes`;
  const [value, unit] =
    bytes < 1_000_000 ? [bytes / 1000, "KB"] : bytes < 1_000_000_000 ? [bytes / 1_000_000, "MB"] : [bytes / 1_000_000_000, "GB"];
  return `${value < 10 ? value.toFixed(1) : Math.round(value)} ${unit}`;
}

function inBase64(part: Blob): Promise<string> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(String(reader.result).split(",")[1] ?? "");
    // The file was moved or changed, or the app may not read it any more.
    reader.onerror = () => reject("file_changed");
    reader.readAsDataURL(part);
  });
}

/** Copies the file into the app and offers it. Nothing is sent before they accept. */
export async function offer(to: string, file: File, onProgress: (done: number) => void, wanted: () => boolean) {
  const token = await api.beginFile(to, file.name, file.size);
  try {
    for (let at = 0; at < file.size && wanted(); at += PART_BYTES) {
      await api.addFilePart(token, await inBase64(file.slice(at, at + PART_BYTES)));
      onProgress(Math.min(at + PART_BYTES, file.size));
    }
    if (wanted()) return await api.finishFile(token);
  } catch (code) {
    void api.dropFile(token).catch(() => undefined);
    throw code;
  }
  await api.dropFile(token);
}

export function SendFile(props: {
  to: string;
  id: string;
  /** Already chosen from the paper clip's menu. */
  initial?: File;
  onSent: () => Promise<void>;
  close: () => void;
}) {
  const [file, setFile] = useState<File | undefined>(props.initial);
  const [done, setDone] = useState<number>();
  const [error, setError] = useState<string>();
  const open = useRef(true);
  useEffect(() => {
    open.current = true;
    return () => {
      open.current = false;
    };
  }, []);

  async function send(chosen: File) {
    setError(undefined);
    setDone(0);
    try {
      await offer(props.id, chosen, (bytes) => open.current && setDone(bytes), () => open.current);
      if (!open.current) return;
      await props.onSent();
      props.close();
    } catch (code) {
      if (open.current) setError(errorMessage(code));
    }
    if (open.current) setDone(undefined);
  }

  const busy = done !== undefined;
  return (
    <div className="share">
      <FilePick
        id="file"
        label={`File to send to ${props.to}`}
        file={file}
        disabled={busy}
        onChoose={(chosen) => {
          setError(undefined);
          setFile(chosen);
        }}
      />
      {file && <Preview file={file} />}
      {file && (
        <p>
          Send {file.name} ({sizeText(file.size)}) to {props.to}? They can keep it and show it to others.
        </p>
      )}
      {busy && file && (
        <p>
          <progress aria-label="Preparing" max={file.size} value={done} /> Preparing
        </p>
      )}
      <div className="actions">
        {file && <button className="main" disabled={busy} onClick={() => void send(file)}>Send file</button>}
        <button onClick={props.close}>Don't send</button>
      </div>
      <p className="error" role="alert">{error}</p>
    </div>
  );
}

const INCOMING: Record<string, string> = {
  offered: "Wants to send you this file",
  paused: "Paused",
  no_space: "Stopped: there isn't enough free space. Free some, then continue.",
  received: "Received and checked",
  declined: "You declined it",
  failed: "Stopped: what arrived was not the file that was offered",
  gone: "No longer offered",
};

const OUTGOING: Record<string, string> = {
  received: "They have all of it",
  declined: "They declined it",
  cancelled: "No longer offered",
};

const WARNINGS = {
  program: "This kind of file can run a program. Open it only if you expected it and trust them.",
  mismatch: "The content doesn't match the ending of its name. Be careful with it.",
};

/** Says only what is known: "Received" comes after the whole file was checked. */
function status(message: Message, link: Nearby | undefined): string {
  const file = message.file!;
  const known = (message.outgoing ? OUTGOING : INCOMING)[file.state];
  if (known) return known;
  if (message.outgoing) {
    if (message.state !== "delivered") return "Offered";
    return file.done > 0 ? "Sending" : "Waiting for them to accept";
  }
  if (file.done === file.size) return "Checking";
  if (!link) return "Waiting to connect";
  if (file.needs_wifi && link.route === "bluetooth") return "Too large for Bluetooth. Waiting for local Wi-Fi or the internet.";
  return link.route === "bluetooth" ? "Receiving over Bluetooth. This can take several minutes." : "Receiving";
}

export function FileCard(props: {
  message: Message;
  /** The other person, or the group for a file that we sent there. */
  person: string;
  /** The conversation or group it is in. */
  chat?: string;
  /** Said instead of the usual status. */
  status?: string;
  link: Nearby | undefined;
  run: (change: Promise<Snapshot>) => void;
}) {
  const { message, person } = props;
  const [saved, setSaved] = useState<string>();
  const [saving, setSaving] = useState(false);
  const file = message.file!;
  const { state } = file;
  const answer = (choice: "accept" | "pause" | "stop") =>
    props.run(api.answerFile(person, message.id, message.outgoing, choice));
  const [deleting, setDeleting] = useState(false);
  const moving = !message.outgoing ? ["getting", "paused", "no_space"].includes(state) : state === "offered" && file.done > 0;

  const finished = message.outgoing
    ? state !== "offered"
    : ["received", "declined", "failed", "gone"].includes(state);

  async function save() {
    setSaving(true);
    setSaved(undefined);
    try {
      const name = await api.saveFile(person, message.id);
      setSaved(name.includes("/") ? `Saved as ${name}` : `Saved in Downloads as ${name}`);
    } catch (code) {
      setSaved(errorMessage(code));
    }
    setSaving(false);
  }

  return (
    <div className="file">
      <p>
        <strong>{message.text}</strong>
        {"\n"}
        {sizeText(file.size)} · {props.status ?? status(message, props.link)}
      </p>
      {moving && <progress aria-label={`Progress of ${message.text}`} max={file.size} value={file.done} />}
      {!message.outgoing && file.warning && ["offered", "received"].includes(state) && (
        <p className="warning">{WARNINGS[file.warning]}</p>
      )}
      {!message.outgoing && state === "received" && !file.warning && mayBeShown(message.text, file.size) && (
        <Received person={person} message={message.id} name={message.text} />
      )}
      <div className="actions">
        {message.outgoing && state === "offered" && <button onClick={() => answer("stop")}>Cancel file</button>}
        {!message.outgoing && (
          <>
            {state === "offered" && <button className="main" onClick={() => answer("accept")}>Accept file</button>}
            {state === "getting" && file.done < file.size && <button onClick={() => answer("pause")}>Pause</button>}
            {["paused", "no_space"].includes(state) && <button onClick={() => answer("accept")}>Continue</button>}
            {state === "failed" && <button onClick={() => answer("accept")}>Try again</button>}
            {state === "received" && (
              <button className="main" disabled={saving} onClick={() => void save()}>{saving ? "Saving…" : ANDROID ? "Save on phone" : "Save"}</button>
            )}
            {["offered", "getting", "paused", "no_space"].includes(state) && (
              <button onClick={() => answer("stop")}>{state === "offered" ? "Decline" : "Cancel file"}</button>
            )}
          </>
        )}
        {finished && !deleting && <button onClick={() => setDeleting(true)}>Delete</button>}
      </div>
      {deleting && (
        <div className="actions">
          <button onClick={() => props.run(api.deleteMessage(props.chat ?? person, message.id, message.outgoing))}>Delete from this device</button>
          <button onClick={() => setDeleting(false)}>Keep it</button>
        </div>
      )}
      <p className="muted" role="status">{saved}</p>
    </div>
  );
}
