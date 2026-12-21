import { useState } from "react";

const REACH = [
  { place: "GitHub", handle: "kosandra0/Final-Hope", copy: "https://github.com/kosandra0/Final-Hope", icon: "M8 7l-5 5 5 5M16 7l5 5-5 5M14 4l-4 16" },
  { place: "Instagram", handle: "i.have.lost.it.all", copy: "https://www.instagram.com/i.have.lost.it.all/", icon: "M4 8a4 4 0 0 1 4-4h8a4 4 0 0 1 4 4v8a4 4 0 0 1-4 4H8a4 4 0 0 1-4-4zM12 8.5a3.5 3.5 0 1 0 0 7 3.5 3.5 0 0 0 0-7M17 6.8h.01" },
  { place: "Telegram", handle: "@i_am_the_last_passenger", copy: "https://t.me/i_am_the_last_passenger", icon: "M3 11l18-7-3 16-6-5-3 4v-6l9-7-11 6z" },
  { place: "Discord", handle: "3.11.17", copy: "3.11.17", icon: "M5 5h14v10H9l-4 4zM9 10h.01M15 10h.01" },
] as const;

function Reach() {
  const [copied, setCopied] = useState<string>();
  return (
    <ul className="reach" aria-label="Reach the maker">
      {REACH.map(({ place, handle, copy, icon }) => (
        <li key={place}>
          <svg className="icon" viewBox="0 0 24 24" aria-hidden="true"><path d={icon} /></svg>
          <span className="place">{place}</span>
          <span className="handle mono">{handle}</span>
          <button
            aria-label={`Copy ${place}: ${handle}`}
            onClick={() => void navigator.clipboard.writeText(copy).then(() => setCopied(place), () => setCopied(undefined))}
          >
            {copied === place ? "Copied" : "Copy"}
          </button>
        </li>
      ))}
    </ul>
  );
}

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
      <h3>Reach the maker</h3>
      <Reach />
      <button onClick={() => (licences ? setLicences(undefined) : void show())} aria-expanded={Boolean(licences)}>
        {licences ? "Hide licences" : "Licences of the software used"}
      </button>
      <span role="status"> {state}</span>
      {licences && <pre className="licences" tabIndex={0} aria-label="Licences">{licences}</pre>}
    </section>
  );
}
