import { type CSSProperties, type KeyboardEvent, type PointerEvent, useEffect, useRef, useState } from "react";
import { Icon } from "./Icon";
import { Sheet } from "./Profile";

/** The app asks in its own words before the system is asked; the answer is kept. */
const ALLOWED = "fh-microphone-allowed";
const allowed = () => { try { return localStorage.getItem(ALLOWED) === "yes"; } catch { return false; } };

const MAX_SECONDS = 300;
/** Speech stays clear, and Bluetooth can carry it faster than it was spoken. */
const BITS_PER_SECOND = 16_000;
const TYPE = "audio/webm;codecs=opus";
/** Sliding this far up locks the recording, this far left throws it away. */
const LOCK_PX = 70;
const CANCEL_PX = 110;
/** A shorter press is a tap: it explains instead of sending a click. */
const TAP_MS = 400;

export const clock = (seconds: number) => `${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, "0")}`;

/** "Voice note 2026-12-28 14.02.09.webm" */
export function voiceName(now = new Date()): string {
  const two = (value: number) => String(value).padStart(2, "0");
  return `Voice note ${now.getFullYear()}-${two(now.getMonth() + 1)}-${two(now.getDate())} ${two(now.getHours())}.${two(now.getMinutes())}.${two(now.getSeconds())}.webm`;
}

export function microphoneProblem(problem: unknown): string {
  const name = problem instanceof Error || problem instanceof DOMException ? problem.name : "";
  return name === "NotAllowedError"
    ? "The app may not use the microphone. You can allow it in this device's settings."
    : name === "NotFoundError"
      ? "No microphone was found."
      : "The microphone can't be used now. Another app may be using it.";
}

type Take = { recorder: MediaRecorder; parts: Blob[]; release: () => void };

async function begin(): Promise<Take> {
  const stream = await navigator.mediaDevices.getUserMedia({ audio: true });
  const release = () => stream.getTracks().forEach((track) => track.stop());
  try {
    const recorder = new MediaRecorder(stream, { mimeType: TYPE, audioBitsPerSecond: BITS_PER_SECOND });
    const parts: Blob[] = [];
    recorder.ondataavailable = ({ data }) => data.size > 0 && parts.push(data);
    recorder.start(250);
    return { recorder, parts, release };
  } catch (problem) {
    release();
    throw problem;
  }
}

function end(take: Take): Promise<Blob> {
  return new Promise((resolve) => {
    const done = () => {
      take.release();
      resolve(new Blob(take.parts, { type: "audio/webm" }));
    };
    if (take.recorder.state === "inactive") return done();
    take.recorder.onstop = done;
    take.recorder.stop();
  });
}

type Mode = "idle" | "starting" | "holding" | "locked" | "sending";

/**
 * The microphone at the end of the message box, as in other messengers: hold to record and
 * let go to send; slide up to lock and keep both hands free; slide left to throw it away.
 * Enter or Space starts a locked recording, for the keyboard and screen readers.
 * Nothing is recorded before a press, nor while the app is out of sight.
 */
export function VoiceButton(props: {
  send: (file: File) => Promise<void>;
  onError: (message: string | undefined) => void;
  /** Recording or not, so the message box can make room. */
  onActive?: (active: boolean) => void;
}) {
  const [mode, setModeNow] = useState<Mode>("idle");
  const [seconds, setSeconds] = useState(0);
  const [drag, setDrag] = useState({ x: 0, y: 0 });
  const [hint, setHint] = useState(false);
  const [asking, setAsking] = useState(false);
  const take = useRef<Take>(undefined);
  const modeRef = useRef<Mode>("idle");
  const press = useRef({ x: 0, y: 0, at: 0, released: false, pointer: -1 });
  const open = useRef(true);
  const active = useRef(props.onActive);
  active.current = props.onActive;

  function setMode(next: Mode) {
    modeRef.current = next;
    setModeNow(next);
    active.current?.(next !== "idle");
  }

  async function discard() {
    const now = take.current;
    take.current = undefined;
    if (now) await end(now);
    if (open.current) {
      setMode("idle");
      setDrag({ x: 0, y: 0 });
    }
  }

  async function finish() {
    const now = take.current;
    take.current = undefined;
    if (!now) return;
    setMode("sending");
    const blob = await end(now);
    try {
      if (blob.size === 0) throw new Error("empty");
      await props.send(new File([blob], voiceName(), { type: "audio/webm" }));
    } catch (code) {
      if (open.current) props.onError(typeof code === "string" ? code : "The voice note couldn't be sent.");
    }
    if (open.current) {
      setMode("idle");
      setDrag({ x: 0, y: 0 });
    }
  }

  async function start(locked: boolean) {
    props.onError(undefined);
    if (!allowed()) {
      setAsking(true);
      return;
    }
    setHint(false);
    setSeconds(0);
    setMode("starting");
    try {
      const now = await begin();
      if (!open.current || document.hidden) {
        await end(now);
        return;
      }
      take.current = now;
      // Let go while the microphone was still being opened: that was a tap.
      if (!locked && press.current.released) {
        await discard();
        setHint(true);
        return;
      }
      setMode(locked ? "locked" : "holding");
    } catch (problem) {
      if (!open.current) return;
      props.onError(microphoneProblem(problem));
      setMode("idle");
    }
  }

  useEffect(() => {
    open.current = true;
    const hide = () => document.hidden && void discard();
    document.addEventListener("visibilitychange", hide);
    return () => {
      open.current = false;
      document.removeEventListener("visibilitychange", hide);
      const now = take.current;
      take.current = undefined;
      if (now) void end(now);
    };
  }, []);

  const recording = mode === "holding" || mode === "locked";
  useEffect(() => {
    if (!recording) return;
    const began = Date.now();
    const timer = setInterval(() => {
      const now = Math.floor((Date.now() - began) / 1000);
      setSeconds(now);
      if (now >= MAX_SECONDS) void finish();
    }, 250);
    return () => clearInterval(timer);
  }, [recording]);

  useEffect(() => {
    if (!hint) return;
    const timer = setTimeout(() => setHint(false), 2600);
    return () => clearTimeout(timer);
  }, [hint]);

  function onPointerDown(event: PointerEvent<HTMLButtonElement>) {
    if (modeRef.current === "locked") return;
    if (modeRef.current !== "idle" || event.button > 0) return;
    event.preventDefault();
    try {
      // Keeps the moves coming when the finger leaves the button.
      event.currentTarget.setPointerCapture(event.pointerId);
    } catch {
      // Not every pointer can be captured; the button still gets its own events.
    }
    press.current = { x: event.clientX, y: event.clientY, at: Date.now(), released: false, pointer: event.pointerId };
    void start(false);
  }

  function onPointerMove(event: PointerEvent<HTMLButtonElement>) {
    if (event.pointerId !== press.current.pointer || press.current.released) return;
    const x = Math.min(0, event.clientX - press.current.x);
    const y = Math.min(0, event.clientY - press.current.y);
    setDrag({ x, y });
    if (modeRef.current !== "holding") return;
    if (-y > LOCK_PX) {
      press.current.released = true;
      setMode("locked");
      setDrag({ x: 0, y: 0 });
    } else if (-x > CANCEL_PX) {
      press.current.released = true;
      void discard();
    }
  }

  function onPointerUp(event: PointerEvent<HTMLButtonElement>) {
    if (event.pointerId !== press.current.pointer || press.current.released) return;
    press.current.released = true;
    if (modeRef.current === "starting") return; // start() sees the release.
    if (modeRef.current !== "holding") return;
    if (Date.now() - press.current.at < TAP_MS) {
      void discard();
      setHint(true);
      return;
    }
    void finish();
  }

  function onPointerCancel(event: PointerEvent<HTMLButtonElement>) {
    if (event.pointerId !== press.current.pointer || press.current.released) return;
    press.current.released = true;
    if (modeRef.current === "holding") void discard();
  }

  function onKeyDown(event: KeyboardEvent<HTMLButtonElement>) {
    if ((event.key === "Enter" || event.key === " ") && modeRef.current === "idle") {
      event.preventDefault();
      press.current.released = true;
      void start(true);
    }
  }

  const style = {
    "--drag-x": `${drag.x}px`,
    "--drag-y": `${drag.y}px`,
    "--lock": Math.min(1, -drag.y / LOCK_PX),
    "--cancel": Math.min(1, -drag.x / CANCEL_PX),
  } as CSSProperties;

  return (
    <div className="voice" data-mode={mode} style={style}>
      {(recording || mode === "sending") && (
        <div className="rec-bar" role="status" aria-live="polite">
          <span className="rec-dot" aria-hidden="true" />
          <span className="rec-time mono">{mode === "sending" ? "Sending…" : clock(seconds)}</span>
          {mode === "holding" && (
            <span className="rec-slide" aria-hidden="true">
              <Icon name="back" /> Slide to cancel
            </span>
          )}
          {mode === "locked" && (
            <button type="button" className="rec-delete round" aria-label="Delete recording" onClick={() => void discard()}>
              <Icon name="close" />
            </button>
          )}
          <span className="rec-wave" aria-hidden="true">
            {Array.from({ length: 12 }, (_, index) => <i key={index} style={{ "--i": index } as CSSProperties} />)}
          </span>
        </div>
      )}
      {mode === "holding" && (
        <span className="rec-lock" aria-hidden="true">
          <svg viewBox="0 0 24 24" width="18" height="18" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round">
            <rect x="5" y="11" width="14" height="9" rx="1.5" />
            <path d="M8 11V8a4 4 0 0 1 8 0" className="rec-shackle" />
          </svg>
          <span className="rec-up">▲</span>
        </span>
      )}
      {hint && <span className="rec-hint" role="status">Hold to record, let go to send</span>}
      {mode === "locked" ? (
        <button type="button" className="main round" aria-label="Send voice note" onClick={() => void finish()}>
          <Icon name="send" />
        </button>
      ) : (
        <button
          type="button"
          className="main round mic"
          aria-label={mode === "holding" ? "Recording. Let go to send" : "Record a voice note"}
          aria-pressed={mode === "holding"}
          disabled={mode === "sending"}
          onPointerDown={onPointerDown}
          onPointerMove={onPointerMove}
          onPointerUp={onPointerUp}
          onPointerCancel={onPointerCancel}
          onKeyDown={onKeyDown}
          onContextMenu={(event) => event.preventDefault()}
        >
          <Icon name="voice" />
        </button>
      )}
      {asking && (
        <Sheet title="Microphone" className="permit" keep onClose={() => setAsking(false)}>
          <div className="permit-emblem" aria-hidden="true"><span /><span /><Icon name="voice" /></div>
          <p>FINAL-HOPE needs the microphone to record voice notes. Nothing is recorded until you hold the button, and voice notes go only to the person you send them to.</p>
          <div className="permit-actions">
            <button type="button" onClick={() => setAsking(false)}>Not now</button>
            <button
              type="button"
              className="main"
              onClick={() => {
                try { localStorage.setItem(ALLOWED, "yes"); } catch { /* kept for this session only */ }
                setAsking(false);
                void start(true);
              }}
            >
              Allow microphone
            </button>
          </div>
        </Sheet>
      )}
    </div>
  );
}
