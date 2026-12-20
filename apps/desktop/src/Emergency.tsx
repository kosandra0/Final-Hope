import { useEffect, useState } from "react";
import { type AlertKind, type AlertNote, api, errorMessage, type Snapshot } from "./api";
import { STATES } from "./Messages";
import { useVisible } from "./visible";

export const ALERTS: Record<AlertKind, string> = {
  help: "I need help",
  medical: "I need medical help",
  supplies: "I need shelter or supplies",
  danger: "Danger nearby",
  safe: "I am safe",
};
const KINDS = Object.keys(ALERTS) as AlertKind[];
const MAX_TEXT = 500;
const time = (ms: number) => new Date(ms).toLocaleString([], { dateStyle: "medium", timeStyle: "short" });

export function Emergency({ snapshot, onChange }: { snapshot: Snapshot; onChange: (snapshot: Snapshot) => void }) {
  const [notes, setNotes] = useState<AlertNote[]>([]);
  const [error, setError] = useState<string>();
  const visible = useVisible();

  // Every change in the app brings a new snapshot, so this also runs for new alerts.
  useEffect(() => {
    if (!visible) return;
    let current = true;
    api.alerts().then(
      (list) => current && setNotes(list),
      (code) => current && setError(errorMessage(code)),
    );
    return () => {
      current = false;
    };
  }, [snapshot, visible]);

  const received = notes.filter((note) => !note.outgoing);
  const sent = new Map<number, AlertNote[]>();
  for (const note of notes) {
    if (note.outgoing) sent.set(note.sent_at_ms, [...(sent.get(note.sent_at_ms) ?? []), note]);
  }
  return (
    <>
      <p className="warning">
        This app can't reach emergency services. If a phone call is possible, call them first.
      </p>
      <p className="error" role="alert">{error}</p>
      <Compose snapshot={snapshot} onChange={onChange} />
      <section aria-labelledby="received">
        <h2 id="received">Alerts from your contacts</h2>
        {received.length === 0 && <p className="muted">None.</p>}
        <ul className="alerts">
          {received.map((note) => (
            <li key={`${note.contact}${note.received_at_ms}`}>
              <p>
                <strong>{note.username}: {ALERTS[note.alert]}</strong>
              </p>
              {note.text && <p className="text">{note.text}</p>}
              <p className="muted">
                {note.verified ? "Verified contact" : "Not verified: this could be someone else using the name"} · Sent{" "}
                {time(note.sent_at_ms)} by their clock · Arrived {time(note.received_at_ms)}
              </p>
            </li>
          ))}
        </ul>
      </section>
      <section aria-labelledby="sent">
        <h2 id="sent">Alerts you sent</h2>
        {sent.size === 0 && <p className="muted">None.</p>}
        <ul className="alerts">
          {[...sent.values()].flatMap((group) => group.slice(0, 1).map(({ alert, text, sent_at_ms }) => (
            <li key={sent_at_ms}>
              <p>
                <strong>{ALERTS[alert]}</strong> <span className="muted">{time(sent_at_ms)}</span>
              </p>
              {text && <p className="text">{text}</p>}
              <p>Delivered to {group.filter(({ state }) => state === "delivered").length} of {group.length}</p>
              <ul>
                {group.map((note) => (
                  <li key={note.contact} className="muted">{note.username}: {STATES[note.state] ?? note.state}</li>
                ))}
              </ul>
            </li>
          )))}
        </ul>
      </section>
    </>
  );
}

function Compose({ snapshot, onChange }: { snapshot: Snapshot; onChange: (snapshot: Snapshot) => void }) {
  const [alert, setAlert] = useState<AlertKind>();
  const [text, setText] = useState("");
  const [review, setReview] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string>();
  const people = snapshot.conversations.filter(({ relationship }) => relationship === "added");
  const connected = people.filter(({ id }) => snapshot.nearby.some((device) => device.id === id));

  async function send() {
    if (!alert) return;
    setBusy(true);
    setError(undefined);
    try {
      onChange(await api.sendAlert(alert, text));
      setAlert(undefined);
      setText("");
      setReview(false);
    } catch (code) {
      setError(errorMessage(code));
    } finally {
      setBusy(false);
    }
  }

  if (review && alert) {
    return (
      <section aria-labelledby="review">
        <h2 id="review">Send this alert?</h2>
        <p>
          <strong>{ALERTS[alert]}</strong>
        </p>
        {text.trim() && <p className="text">{text.trim()}</p>}
        <p>
          To your contacts ({people.length}): {people.map(({ username }) => username).join(", ")}. Connected now:{" "}
          {connected.length}.
        </p>
        <p className="muted">
          They see your name, this text and the time. Your location is not included. Contacts who aren't connected get
          it if they come near within 24 hours. An alert that has arrived can't be taken back.
        </p>
        <p className="error" role="alert">{error}</p>
        <div className="actions">
          <button className="urgent" disabled={busy} onClick={() => void send()}>Send alert</button>
          <button disabled={busy} onClick={() => setReview(false)}>Go back</button>
        </div>
      </section>
    );
  }
  return (
    <section aria-labelledby="compose">
      <h2 id="compose">Alert your contacts</h2>
      {people.length === 0 ? (
        <p>Add contacts first. Alerts go only to people you have added.</p>
      ) : (
        <form
          className="alarm"
          onSubmit={(event) => {
            event.preventDefault();
            setReview(true);
          }}
        >
          <fieldset>
            <legend>What happened?</legend>
            {KINDS.map((kind) => (
              <label key={kind} className="check">
                <input type="radio" name="alert" checked={alert === kind} onChange={() => setAlert(kind)} />
                {ALERTS[kind]}
              </label>
            ))}
          </fieldset>
          <label htmlFor="alert-text">Details, such as where you are (optional)</label>
          <textarea
            id="alert-text"
            rows={3}
            maxLength={MAX_TEXT}
            value={text}
            onChange={(event) => setText(event.target.value)}
          />
          <button type="submit" className="main" disabled={!alert}>Review alert</button>
        </form>
      )}
    </section>
  );
}
