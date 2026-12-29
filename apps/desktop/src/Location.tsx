import { type FormEvent, useEffect, useRef, useState } from "react";
import { api, errorMessage, type Message, type Place } from "./api";
import { DURATIONS, startLive } from "./live";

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

/**
 * A live location arrives as one message per update. The chat shows one card where it started, with the
 * newest position; the later updates are not listed.
 */
export function collapseLive(messages: Message[]): Message[] {
  const newest = new Map<string, Place>();
  for (const message of messages) {
    const session = message.place?.live_session;
    if (session) newest.set(`${message.outgoing}${session}`, message.place!);
  }
  const shown = new Set<string>();
  return messages.flatMap((message) => {
    const session = message.place?.live_session;
    if (!session) return [message];
    const key = `${message.outgoing}${session}`;
    if (shown.has(key)) return [];
    shown.add(key);
    return [{ ...message, place: newest.get(key)! }];
  });
}

/** Whether a live location is still being shared, by its newest update. */
export function isLive(place: Place, now = Date.now()): boolean {
  const until = place.live_until_ms ?? 0;
  return until > place.taken_at_ms && until > now;
}

const time = (ms: number) => new Date(ms).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });

export function LivePlaceNote({ place, own, onStop }: { place: Place; own: boolean; onStop?: () => void }) {
  const [, tick] = useState(0);
  const live = isLive(place);
  // Turns into "ended" by itself when the time is up.
  useEffect(() => {
    if (!live) return;
    const timer = setTimeout(() => tick((n) => n + 1), Math.max(1000, (place.live_until_ms ?? 0) - Date.now()));
    return () => clearTimeout(timer);
  }, [live, place.live_until_ms]);
  const [copied, setCopied] = useState(false);
  return (
    <div className={live ? "live-place on" : "live-place"}>
      <p>
        <strong>
          {live && <span className="live-dot" aria-hidden="true" />}
          {own ? "Your live location" : "Live location"}
        </strong>
        {"\n"}
        <span className="mono">{coordinates(place)}</span>
        {"\n"}
        {live
          ? `Updated ${time(place.taken_at_ms)}${place.accuracy_m ? `, within about ${place.accuracy_m} m` : ""}. Live until ${time(place.live_until_ms!)}`
          : `Ended. Last position ${time(place.taken_at_ms)}`}
      </p>
      <div className="actions">
        <button onClick={() => void navigator.clipboard.writeText(coordinates(place)).then(() => setCopied(true), () => setCopied(false))}>
          {copied ? "Copied" : "Copy coordinates"}
        </button>
        {own && live && onStop && <button onClick={onStop}>Stop sharing</button>}
      </div>
    </div>
  );
}

/** Nothing is sent before the person has seen the position and pressed "Send". */
export function SharePlace(props: { to: string; contact?: string; send: (place: Place) => Promise<void>; close: () => void; onLive?: () => void }) {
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
          {ANDROID && props.contact && (
            <fieldset className="live-choice">
              <legend>Share live location</legend>
              <p className="muted">
                Your position goes to {props.to} every minute while FINAL-HOPE runs, until the time is up or you stop it.
              </p>
              <div className="actions">
                {DURATIONS.map((duration) => (
                  <button
                    key={duration.ms}
                    disabled={searching}
                    onClick={() => {
                      setError(undefined);
                      setSearching(true);
                      startLive(props.contact!, duration.ms).then(
                        () => {
                          props.onLive?.();
                          props.close();
                        },
                        (code) => open.current && (setError(errorMessage(code)), setSearching(false)),
                      );
                    }}
                  >
                    {duration.label}
                  </button>
                ))}
              </div>
            </fieldset>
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
