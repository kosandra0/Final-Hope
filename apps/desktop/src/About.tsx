import { useState } from "react";

const REACH = [
  ["GitHub", "github.com/kosandra0/Final-Hope"],
  ["Instagram", "i.have.lost.it.all"],
  ["Telegram", "@i_am_the_last_passenger"],
  ["Discord", "3.11.17"],
] as const;

/** Nothing here opens a web page by itself: the app works without the internet. */
export function About({ version }: { version: string }) {
  const [licences, setLicences] = useState<string>();
  const [state, setState] = useState("");
  async function show() {
    setState("Opening…");
    try {
      setLicences((await import("../../../THIRD_PARTY_LICENSES.md?raw")).default);
      setState("");
    } catch {
      setState("The licences could not be opened.");
    }
  }
  return (
    <section aria-labelledby="about">
      <h2 id="about">About</h2>
      <p>FINAL-HOPE {version}. Encrypted messages without an account: between nearby devices without the internet, or anywhere with it.</p>
      <p className="muted">
        The encryption uses established building blocks, but no independent expert has reviewed this app. Don't rely on
        it alone when your safety depends on it.
      </p>
      <dl>
        {REACH.map(([place, name]) => (
          <div key={place}>
            <dt>{place}</dt>
            <dd className="mono">{name}</dd>
          </div>
        ))}
      </dl>
      <button onClick={() => (licences ? setLicences(undefined) : void show())} aria-expanded={Boolean(licences)}>
        {licences ? "Hide licences" : "Licences of the software used"}
      </button>
      <span role="status"> {state}</span>
      {licences && <pre className="licences" tabIndex={0} aria-label="Licences">{licences}</pre>}
    </section>
  );
}
