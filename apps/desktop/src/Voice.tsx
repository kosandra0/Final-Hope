import { useEffect, useRef, useState } from "react";
import { errorMessage } from "./api";
import { offer } from "./Files";
import { Sound } from "./Picture";

const MAX_SECONDS = 300;
/** Speech stays clear, and Bluetooth can carry it faster than it was spoken. */
const BITS_PER_SECOND = 16_000;
const TYPE = "audio/webm;codecs=opus";

const clock = (seconds: number) => `${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, "0")}`;

/** Records only after a tap, only while the app is on the screen, and sends nothing by itself. */
export function VoiceNote(props: { to: string; id: string; onSent: () => Promise<void>; close: () => void }) {
  const [state, setState] = useState<"ready" | "asking" | "recording" | "sending">("ready");
  const [seconds, setSeconds] = useState(0);
  const [sound, setSound] = useState<Blob>();
  const [error, setError] = useState<string>();
  const recorder = useRef<MediaRecorder>(undefined);
  const open = useRef(true);

  const stop = () => {
    if (recorder.current?.state === "recording") recorder.current.stop();
  };
  useEffect(() => {
    open.current = true;
    const hide = () => document.hidden && stop();
    document.addEventListener("visibilitychange", hide);
    return () => {
      open.current = false;
      document.removeEventListener("visibilitychange", hide);
      stop();
    };
  }, []);
  useEffect(() => {
    if (state !== "recording") return;
    const began = Date.now();
    const timer = setInterval(() => {
      const now = Math.floor((Date.now() - began) / 1000);
      setSeconds(now);
      if (now >= MAX_SECONDS) stop();
    }, 250);
    return () => clearInterval(timer);
  }, [state]);

  async function record() {
    setError(undefined);
    setSound(undefined);
    setSeconds(0);
    setState("asking");
    try {
      const stream = await navigator.mediaDevices.getUserMedia({ audio: true });
      const release = () => stream.getTracks().forEach((track) => track.stop());
      if (!open.current || document.hidden) {
        release();
        if (open.current) setState("ready");
        return;
      }
      const parts: Blob[] = [];
      try {
        recorder.current = new MediaRecorder(stream, { mimeType: TYPE, audioBitsPerSecond: BITS_PER_SECOND });
        recorder.current.ondataavailable = ({ data }) => parts.push(data);
        recorder.current.onstop = () => {
          release();
          if (!open.current) return;
          setSound(new Blob(parts, { type: "audio/webm" }));
          setState("ready");
        };
        recorder.current.start();
      } catch (problem) {
        release();
        throw problem;
      }
      setState("recording");
    } catch (problem) {
      if (!open.current) return;
      const name = problem instanceof Error ? problem.name : "";
      setError(
        name === "NotAllowedError"
          ? "The app may not use the microphone. You can allow it in this device's settings."
          : name === "NotFoundError"
            ? "No microphone was found."
            : "The microphone can't be used now. Another app may be using it.",
      );
      setState("ready");
    }
  }

  async function send(blob: Blob) {
    setState("sending");
    setError(undefined);
    const now = new Date();
    const two = (value: number) => String(value).padStart(2, "0");
    const at = `${now.getFullYear()}-${two(now.getMonth() + 1)}-${two(now.getDate())} ${two(now.getHours())}.${two(now.getMinutes())}.${two(now.getSeconds())}`;
    try {
      await offer(props.id, new File([blob], `Voice note ${at}.webm`), () => undefined, () => open.current);
      if (!open.current) return;
      await props.onSent();
      props.close();
    } catch (code) {
      if (!open.current) return;
      setError(errorMessage(code));
      setState("ready");
    }
  }

  return (
    <div className="share">
      <p role="status">
        {state === "recording"
          ? `Recording ${clock(seconds)}`
          : sound
            ? `Listen before you send it to ${props.to}.`
            : `Record a voice note for ${props.to}, up to 5 minutes. They are asked before they get it.`}
      </p>
      {sound && state !== "recording" && <Sound blob={sound} name="Your recording" />}
      <div className="actions">
        {state === "recording" ? (
          <button className="main" onClick={stop}>Stop recording</button>
        ) : (
          <>
            {sound && <button className="main" disabled={state !== "ready"} onClick={() => void send(sound)}>Send voice note</button>}
            <button className={sound ? undefined : "main"} disabled={state !== "ready"} onClick={() => void record()}>
              {sound ? "Record again" : "Start recording"}
            </button>
          </>
        )}
        <button onClick={props.close}>Don't send</button>
      </div>
      <p className="error" role="alert">{error}</p>
    </div>
  );
}
