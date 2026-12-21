import { useId, useState, type FormEvent } from "react";
import { api, errorMessage, type Snapshot } from "./api";

const LEAST = 12;

/** Settings: makes a sealed backup in Downloads. The passphrase is typed twice. */
export function MakeBackup() {
  const id = useId();
  const [words, setWords] = useState("");
  const [again, setAgain] = useState("");
  const [busy, setBusy] = useState(false);
  const [saved, setSaved] = useState<string>();
  const [error, setError] = useState<string>();
  const problem =
    words && words.length < LEAST
      ? "Use a passphrase of at least 12 characters."
      : again && again !== words
        ? "The two passphrases are not the same."
        : undefined;

  async function onSubmit(event: FormEvent) {
    event.preventDefault();
    if (problem || !words || again !== words) return;
    setBusy(true);
    setError(undefined);
    setSaved(undefined);
    try {
      setSaved(await api.exportBackup(words));
      setWords("");
      setAgain("");
    } catch (code) {
      setError(errorMessage(code));
    } finally {
      setBusy(false);
    }
  }

  return (
    <form onSubmit={onSubmit} className="backup">
      <p>
        A backup holds your identity, contacts, groups and messages, sealed with a passphrase you choose. Files and
        pictures are not in it. It is saved in Downloads; keep it somewhere safe. Anyone with the file and the
        passphrase can act as you.
      </p>
      <p className="muted">
        Without the passphrase nobody can open it, and it can't be recovered. Use the identity on one device at a time.
      </p>
      <label htmlFor={`${id}-words`}>Passphrase</label>
      <input id={`${id}-words`} type="password" value={words} onChange={(event) => setWords(event.target.value)} autoComplete="new-password" />
      <label htmlFor={`${id}-again`}>The same passphrase again</label>
      <input id={`${id}-again`} type="password" value={again} onChange={(event) => setAgain(event.target.value)} autoComplete="new-password" />
      <p className="error" role="alert">{error ?? problem}</p>
      <button type="submit" className="main" disabled={busy || !words || again !== words || Boolean(problem)}>
        {busy ? "Sealing… this takes a few seconds" : "Make a backup"}
      </button>
      <span role="status" className="saved">{saved ? `Saved in Downloads as ${saved}` : ""}</span>
    </form>
  );
}

function asBase64(file: File): Promise<string> {
  return new Promise((done, failed) => {
    const reader = new FileReader();
    reader.onload = () => done(String(reader.result).split(",", 2)[1] ?? "");
    reader.onerror = () => failed("backup_not_one");
    reader.readAsDataURL(file);
  });
}

/** First screen: restores a backup instead of making a new identity. */
export function RestoreBackup(props: { onDone: (snapshot: Snapshot) => void }) {
  const id = useId();
  const [open, setOpen] = useState(false);
  const [file, setFile] = useState<File>();
  const [words, setWords] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string>();

  async function onSubmit(event: FormEvent) {
    event.preventDefault();
    if (!file || !words) return;
    setBusy(true);
    setError(undefined);
    try {
      props.onDone(await api.restoreBackup(await asBase64(file), words));
    } catch (code) {
      setError(errorMessage(code));
    } finally {
      setBusy(false);
    }
  }

  if (!open) {
    return <button onClick={() => setOpen(true)}>Restore from a backup</button>;
  }
  return (
    <form onSubmit={onSubmit} className="backup" aria-label="Restore from a backup">
      <label htmlFor={`${id}-file`}>Backup file</label>
      <input id={`${id}-file`} type="file" accept=".fhb" onChange={(event) => setFile(event.target.files?.[0])} />
      <label htmlFor={`${id}-words`}>Passphrase</label>
      <input id={`${id}-words`} type="password" value={words} onChange={(event) => setWords(event.target.value)} autoComplete="current-password" />
      <p className="muted">All connections start off; turn on what you want afterwards. Stop using the old device.</p>
      <p className="error" role="alert">{error}</p>
      <button type="submit" className="main" disabled={busy || !file || !words}>
        {busy ? "Opening… this takes a few seconds" : "Restore"}
      </button>
    </form>
  );
}
