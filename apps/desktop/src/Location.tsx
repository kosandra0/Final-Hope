import { type FormEvent, useEffect, useRef, useState } from "react";
import { api, errorMessage, type Place } from "./api";

const ANDROID = /Android/.test(navigator.userAgent);

/** Five decimals are about one metre. */
export const coordinates = (place: Place) => `${place.latitude.toFixed(5)}, ${place.longitude.toFixed(5)}`;

/** "12.97, 77.59", as people copy it from a map. Returns nothing if it isn't that. */
export function parseCoordinates(text: string): Place | undefined {
  const match = text.trim().match(/^(-?\d{1,3}(?:\.\d+)?)(?:\s*,\s*|\s+)(-?\d{1,3}(?:\.\d+)?)$/);
  if (!match) return undefined;
  return { latitude: Number(match[1]), longitude: Number(match[2]), accuracy_m: null, taken_at_ms: Date.now() };
}

export function PlaceNote({ place, own }: { place: Place; own: boolean }) {
  const [copied, setCopied] = useState(false);
  const taken = new Date(place.taken_at_ms).toLocaleString([], { dateStyle: "medium", timeStyle: "short" });
  return (
    <>
      <p>
        <strong>{own ? "You shared a place" : "Shared a place"}</strong>
        {"\n"}
        <span className="mono">{coordinates(place)}</span>
        {"\n"}
        {place.accuracy_m === null ? `Typed in, ${taken}` : `Within about ${place.accuracy_m} m, measured ${taken}`}
      </p>
      <button
        onClick={() => {
          void navigator.clipboard.writeText(coordinates(place)).then(() => setCopied(true), () => setCopied(false));
        }}
      >
        {copied ? "Copied" : "Copy coordinates"}
      </button>
    </>
  );
}

/** Nothing is sent before the person has seen the position and pressed "Send". */
export function SharePlace(props: { to: string; send: (place: Place) => Promise<void>; close: () => void }) {
  const [place, setPlace] = useState<Place>();
  const [typed, setTyped] = useState("");
  const [searching, setSearching] = useState(false);
  const [error, setError] = useState<string>();
  const open = useRef(true);
  useEffect(() => {
    open.current = true;
    return () => {
      open.current = false;
    };
  }, []);

  function find() {
    setError(undefined);
    setSearching(true);
    api
      .findPlace()
      .then((found) => open.current && setPlace(found), (code) => open.current && setError(errorMessage(code)))
      .finally(() => open.current && setSearching(false));
  }

  function review(event: FormEvent) {
    event.preventDefault();
    const found = parseCoordinates(typed);
    setError(found ? undefined : "Write it like this: 12.97160, 77.59460");
    setPlace(found);
  }

  return (
    <div className="share">
      {place ? (
        <>
          <p>
            Send this place to {props.to}? <span className="mono">{coordinates(place)}</span>
            {place.accuracy_m !== null && `, within about ${place.accuracy_m} m`}
          </p>
          <p className="muted">It is sent once. They can keep it and show it to others.</p>
          <div className="actions">
            <button className="main" onClick={() => props.send(place).then(props.close, (code) => setError(errorMessage(code)))}>Send place</button>
            <button onClick={() => setPlace(undefined)}>Change</button>
            <button onClick={props.close}>Don't send</button>
          </div>
        </>
      ) : (
        <>
          {ANDROID && (
            <button disabled={searching} onClick={find}>{searching ? "Looking for GPS…" : "Use my position"}</button>
          )}
          <form className="stacked" onSubmit={review}>
            <label htmlFor="coordinates">Latitude and longitude</label>
            <input id="coordinates" value={typed} autoComplete="off" spellCheck={false} onChange={(event) => setTyped(event.target.value)} />
            <div className="actions">
              <button type="submit">Review place</button>
              <button type="button" onClick={props.close}>Don't send</button>
            </div>
          </form>
        </>
      )}
      <p className="error" role="alert">{error}</p>
    </div>
  );
}
