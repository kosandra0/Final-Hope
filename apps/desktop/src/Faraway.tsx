import { useState } from "react";
import { api, errorMessage, type Snapshot } from "./api";

/** Becoming contacts without being near each other, with a code sent some other way. */
export function Faraway({ snapshot, onChange }: { snapshot: Snapshot; onChange: (snapshot: Snapshot) => void }) {
  const [code, setCode] = useState("");
  const [note, setNote] = useState("");
  const [error, setError] = useState<string>();
  const [name, setName] = useState("");
  const [found, setFound] = useState<{ name: string; code: string }>();
  const [finding, setFinding] = useState(false);
  const [findError, setFindError] = useState<string>();
  const own = snapshot.code ?? "";

  async function copy() {
    try {
      await navigator.clipboard.writeText(own);
      setNote("Copied");
    } catch {
      setNote("Select the code and copy it yourself");
    }
  }

  /** The system's own share sheet: on the PC, or through Android when the page has none. */
  async function share() {
    const text = `Add me on FINAL-HOPE, an encrypted messenger that works without an account. My code:\n${own}\nGet the app: https://kosandra0.github.io/Final-Hope/`;
    try {
      if (navigator.share) await navigator.share({ title: "My FINAL-HOPE code", text });
      else await api.shareText(text);
      setNote("");
    } catch (reason) {
      if ((reason as Error)?.name !== "AbortError") void copy();
    }
  }

  async function add() {
    setError(undefined);
    setNote("");
    try {
      onChange(await api.addByCode(code));
      setCode("");
    } catch (reason) {
      setError(errorMessage(reason));
    }
  }

  async function find() {
    setFindError(undefined);
    setFound(undefined);
    setFinding(true);
    try {
      const wanted = name.trim();
      setFound({ name: wanted, code: await api.findByName(wanted) });
    } catch (reason) {
      setFindError(errorMessage(reason));
    }
    setFinding(false);
  }

  async function addFound(code: string) {
    setFindError(undefined);
    try {
      onChange(await api.addByCode(code));
      setFound(undefined);
      setName("");
    } catch (reason) {
      setFindError(errorMessage(reason));
    }
  }

  return (
    <section aria-labelledby="faraway">
      <h2 id="faraway">Add someone far away</h2>
      <p>
        Send your code to the other person in any other app, and enter theirs here. Both devices need the internet
        connection turned on.
      </p>
      <label htmlFor="own-code">Your code</label>
      <div className="code">
        <input id="own-code" className="mono" value={own} readOnly onFocus={(event) => event.target.select()} />
        <button onClick={() => void copy()}>Copy code</button>
        <button className="main" onClick={() => void share()} disabled={!own}>Share code</button>
      </div>
      <span role="status" className="saved">{note}</span>
      <form
        onSubmit={(event) => {
          event.preventDefault();
          void add();
        }}
      >
        <label htmlFor="their-code">Their code</label>
        <div className="code">
          <input
            id="their-code"
            className="mono"
            value={code}
            onChange={(event) => setCode(event.target.value)}
            aria-invalid={Boolean(error)}
            autoComplete="off"
            spellCheck={false}
          />
          <button type="submit" className="main">Add person</button>
        </div>
        <p className="error" role="alert">{error}</p>
      </form>
      <form
        onSubmit={(event) => {
          event.preventDefault();
          void find();
        }}
      >
        <label htmlFor="their-name">Or find them by username</label>
        <div className="code">
          <input
            id="their-name"
            value={name}
            onChange={(event) => setName(event.target.value)}
            aria-invalid={Boolean(findError)}
            autoComplete="off"
            autoCapitalize="none"
            spellCheck={false}
          />
          <button type="submit" disabled={finding || !name.trim()}>{finding ? "Looking…" : "Find"}</button>
        </div>
        <p className="muted">Works only for people who turned on "Let people find me by my username" in Settings.</p>
        <p className="error" role="alert">{findError}</p>
      </form>
      {found && (
        <div className="system-row update-ready" role="status">
          <div>
            <b>Found a code for {found.name}</b>
            <p className="mono">{found.code}</p>
            <p className="muted">
              Anyone could have put a code under this name. Add it only if you expect this person, and compare the safety
              numbers with them under Verify.
            </p>
          </div>
          <button className="main" onClick={() => void addFound(found.code)}>
            Add person
          </button>
        </div>
      )}
      {snapshot.expected.length > 0 && (
        <>
          <h3>Waiting for them to come online</h3>
          <ul className="people">
            {snapshot.expected.map((person) => (
              <li key={person.id}>
                <span className="mono">{person.short_code}</span>
                <button
                  onClick={() => api.stopExpecting(person.id).then(onChange, (reason) => setError(errorMessage(reason)))}
                  aria-label={`Stop waiting for ${person.short_code}`}
                >
                  Remove
                </button>
              </li>
            ))}
          </ul>
        </>
      )}
      <p className="muted">
        Anyone who has your code can try to reach you, so give it only to people you know. They appear under Connected
        now, and you decide whether to add them.
      </p>
    </section>
  );
}
