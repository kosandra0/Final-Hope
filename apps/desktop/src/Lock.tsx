import { type FormEvent, useEffect, useId, useState } from "react";
import { Icon } from "./Icon";
import { Backdrop } from "./Astra";
import { Field } from "./Field";
import logo from "./logo.png";
import { api, errorMessage, type Snapshot } from "./api";

/** How long the app may be out of sight before it asks for the PIN again. */
export const RELOCK_AFTER_MS = 30_000;

const KEYS = ["1", "2", "3", "4", "5", "6", "7", "8", "9"];

/** Seconds until `at`, counting down while it is in the future. */
function useSecondsUntil(at: number) {
  const [now, setNow] = useState(Date.now);
  useEffect(() => {
    if (at <= now) return;
    const timer = setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(timer);
  }, [at, now]);
  return Math.max(0, Math.ceil((at - now) / 1000));
}

/** Shown instead of the app until the PIN is entered. Taps and the keyboard both work. */
export function LockScreen(props: { snapshot: Snapshot; onUnlocked: (snapshot: Snapshot) => void }) {
  const digits = props.snapshot.app_lock ?? 4;
  const [pin, setPin] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string>();
  // Each wrong PIN shakes the keypad again.
  const [wrong, setWrong] = useState(0);
  const [retryAt, setRetryAt] = useState(props.snapshot.app_lock_retry_at_ms);
  const wait = useSecondsUntil(retryAt);

  function press(key: string) {
    if (busy || wait > 0) return;
    if (key === "delete") {
      setPin((now) => now.slice(0, -1));
      return;
    }
    if (pin.length >= digits) return;
    const next = pin + key;
    setPin(next);
    setError(undefined);
    if (next.length < digits) return;
    setBusy(true);
    api.unlockApp(next).then(
      (snapshot) => props.onUnlocked(snapshot),
      (code) => {
        setPin("");
        setBusy(false);
        setError(errorMessage(code));
        setWrong((count) => count + 1);
        // A wrong PIN may make the next try wait.
        void api.load().then((snapshot) => setRetryAt(snapshot.app_lock_retry_at_ms), () => undefined);
      },
    );
  }

  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (/^[0-9]$/.test(event.key)) press(event.key);
      else if (event.key === "Backspace") press("delete");
      else return;
      event.preventDefault();
    };
    addEventListener("keydown", onKey);
    return () => removeEventListener("keydown", onKey);
  });

  const state = busy ? "checking" : wait > 0 ? "waiting" : wrong > 0 && error ? "denied" : "locked";
  return (
    <main className="lock" aria-labelledby="lock-title" data-state={state}>
      <Backdrop still={props.snapshot.reduced_motion} />
      <Field still={props.snapshot.reduced_motion} own={false} />
      <div className="lock-frame">
        <p className="lock-line mono" aria-hidden="true">
          <span>FH//VAULT</span>
          <span>{state === "checking" ? "DECRYPTING" : state === "denied" ? "ACCESS DENIED" : state === "waiting" ? "COOLDOWN" : "SEALED"}</span>
        </p>
        <div className="lock-emblem" aria-hidden="true">
          <img className="logo" src={logo} alt="" width={72} height={72} />
          <span className="lock-ring" />
          <span className="lock-ring two" />
        </div>
        <h1 id="lock-title" data-text="Enter your PIN">Enter your PIN</h1>
        <p className="pin-dots" role="img" aria-label={`${pin.length} of ${digits} digits entered`}>
          {Array.from({ length: digits }, (_, n) => (
            <span key={n} className={n < pin.length ? "on" : undefined} />
          ))}
        </p>
        <p className="error" role="alert">
          {wait > 0 ? `Too many wrong PINs. Try again in ${wait} s.` : error}
        </p>
        <div key={wrong} className={["keypad", wrong > 0 && "wrong"].filter(Boolean).join(" ")}>
        {KEYS.map((key) => (
          <button key={key} disabled={busy || wait > 0} onClick={() => press(key)}>{key}</button>
        ))}
        <span />
        <button disabled={busy || wait > 0} onClick={() => press("0")}>0</button>
        <button aria-label="Delete a digit" disabled={busy || pin === ""} onClick={() => press("delete")}>
          <Icon name="back" />
        </button>
        </div>
        <p className="lock-line mono" aria-hidden="true">
          <span>E2EE · LOCAL</span>
          <span>{digits}-DIGIT KEY</span>
        </p>
      </div>
    </main>
  );
}

/** Settings: turn the lock on, change its PIN, or turn it off. */
export function AppLockSettings(props: { snapshot: Snapshot; onChange: (snapshot: Snapshot) => void }) {
  const id = useId();
  const on = props.snapshot.app_lock !== null;
  const [doing, setDoing] = useState<"on" | "change" | "off">();
  const [digits, setDigits] = useState<4 | 6>(4);
  const [current, setCurrent] = useState("");
  const [pin, setPin] = useState("");
  const [again, setAgain] = useState("");
  const [understood, setUnderstood] = useState(false);
  const [error, setError] = useState<string>();

  function close() {
    setDoing(undefined);
    setCurrent("");
    setPin("");
    setAgain("");
    setUnderstood(false);
    setError(undefined);
  }

  function onSubmit(event: FormEvent) {
    event.preventDefault();
    setError(undefined);
    if (doing !== "off" && pin !== again) {
      setError("The two PINs differ.");
      return;
    }
    api.setAppLock(on ? current : null, doing === "off" ? null : pin).then(
      (snapshot) => {
        close();
        props.onChange(snapshot);
      },
      (code) => setError(errorMessage(code)),
    );
  }

  const digitsOnly = (value: string) => value.replace(/\D/g, "");
  const field = (label: string, value: string, set: (value: string) => void, length: number) => (
    <>
      <label htmlFor={`${id}-${label}`}>{label}</label>
      <input
        id={`${id}-${label}`}
        type="password"
        inputMode="numeric"
        autoComplete="off"
        maxLength={length}
        value={value}
        onChange={(event) => set(digitsOnly(event.target.value))}
      />
    </>
  );

  return (
    <section aria-labelledby={`${id}-title`}>
      <h2 id={`${id}-title`}>App lock</h2>
      <p className="muted">
        {on
          ? `On: the app asks for your ${props.snapshot.app_lock}-digit PIN when it opens, and after 30 seconds out of sight.`
          : "Off. With a PIN, people who pick up your unlocked phone or computer can't open your messages."}
      </p>
      {!doing && (
        <div className="actions">
          {on ? (
            <>
              <button onClick={() => setDoing("change")}>Change PIN</button>
              <button onClick={() => setDoing("off")}>Turn off app lock</button>
            </>
          ) : (
            <button onClick={() => setDoing("on")}>Turn on app lock</button>
          )}
        </div>
      )}
      {doing && (
        <form className="pin-form" onSubmit={onSubmit}>
          {on && field("Current PIN", current, setCurrent, props.snapshot.app_lock ?? 6)}
          {doing !== "off" && (
            <>
              <div className="choices" role="radiogroup" aria-label="PIN length">
                {([4, 6] as const).map((length) => (
                  <label key={length} className="check">
                    <input
                      type="radio"
                      name={`${id}-digits`}
                      checked={digits === length}
                      onChange={() => {
                        setDigits(length);
                        setPin("");
                        setAgain("");
                      }}
                    />
                    {length} digits
                  </label>
                ))}
              </div>
              {field("New PIN", pin, setPin, digits)}
              {field("The same PIN again", again, setAgain, digits)}
              {doing === "on" && (
                <label className="check">
                  <input type="checkbox" checked={understood} onChange={(event) => setUnderstood(event.target.checked)} />
                  I understand: a forgotten PIN can't be reset. Then only clearing the app's data, which deletes my
                  messages, or restoring a backup helps.
                </label>
              )}
            </>
          )}
          <p className="muted">The PIN keeps people out of the app. It doesn't encrypt your messages any further.</p>
          <p className="error" role="alert">{error}</p>
          <div className="actions">
            <button
              type="submit"
              className="main"
              disabled={
                (on && current.length < 4) ||
                (doing !== "off" && (pin.length !== digits || again.length !== digits)) ||
                (doing === "on" && !understood)
              }
            >
              {doing === "on" ? "Turn on" : doing === "change" ? "Change PIN" : "Turn off"}
            </button>
            <button type="button" onClick={close}>Cancel</button>
          </div>
        </form>
      )}
    </section>
  );
}
