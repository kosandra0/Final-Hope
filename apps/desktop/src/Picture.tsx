import { useEffect, useRef, useState } from "react";
import { api, errorMessage } from "./api";

const PICTURE = /\.(png|jpe?g|gif|webp)$/i;
const SOUND = /\.(webm|ogg|opus)$/i;
const MAX_BYTES = 20 * 1024 * 1024;

const mayBePicture = (name: string, size: number) => PICTURE.test(name) && size <= MAX_BYTES;
export const mayBeShown = (name: string, size: number) => mayBePicture(name, size) || (SOUND.test(name) && size <= MAX_BYTES);

/** Turns a blob into an address for `<img>`, and frees it at the end. */
function useAddress(blob: Blob | undefined): string | undefined {
  const [address, setAddress] = useState<string>();
  useEffect(() => {
    if (!blob) return setAddress(undefined);
    const made = URL.createObjectURL(blob);
    setAddress(made);
    return () => URL.revokeObjectURL(made);
  }, [blob]);
  return address;
}

/** A picture the person chose themselves, before it is sent. */
export function Preview({ file }: { file: File }) {
  const address = useAddress(mayBePicture(file.name, file.size) ? file : undefined);
  return address ? <img className="picture" src={address} alt={`Preview of ${file.name}`} /> : null;
}

const BARS = 36;

/** Loudness per bar, from the recording itself. Without Web Audio, an even line. */
function usePeaks(blob: Blob): { peaks: number[]; seconds?: number } {
  const [found, setFound] = useState<{ peaks: number[]; seconds?: number }>({ peaks: Array(BARS).fill(0.35) });
  useEffect(() => {
    let live = true;
    const Context = window.AudioContext ?? (window as unknown as { webkitAudioContext?: typeof AudioContext }).webkitAudioContext;
    if (!Context) return;
    const context = new Context();
    void blob
      .arrayBuffer()
      .then((bytes) => context.decodeAudioData(bytes))
      .then((audio) => {
        const samples = audio.getChannelData(0);
        const step = Math.max(1, Math.floor(samples.length / BARS));
        const loud = Array.from({ length: BARS }, (_, bar) => {
          let most = 0;
          for (let i = bar * step; i < Math.min(samples.length, (bar + 1) * step); i += 16) most = Math.max(most, Math.abs(samples[i]!));
          return most;
        });
        const top = Math.max(...loud, 0.01);
        if (live) setFound({ peaks: loud.map((value) => 0.12 + 0.88 * (value / top)), seconds: audio.duration });
      })
      .catch(() => {})
      .finally(() => void context.close().catch(() => {}));
    return () => {
      live = false;
    };
  }, [blob]);
  return found;
}

const clock = (seconds: number) => {
  const whole = Math.max(0, Math.floor(Number.isFinite(seconds) ? seconds : 0));
  return `${Math.floor(whole / 60)}:${String(whole % 60).padStart(2, "0")}`;
};

/** A recording, played in the app's own style. The audio element itself is hidden. */
export function Sound({ blob, name }: { blob: Blob; name: string }) {
  const address = useAddress(blob);
  const sound = useRef<HTMLAudioElement>(null);
  const { peaks, seconds } = usePeaks(blob);
  const [playing, setPlaying] = useState(false);
  const [at, setAt] = useState(0);
  const [length, setLength] = useState<number>();
  // Recorded webm often doesn't know its length until the end, so the decoded one counts too.
  const total = length && Number.isFinite(length) ? length : (seconds ?? 0);
  const done = total > 0 ? Math.min(1, at / total) : 0;

  const seek = (part: number) => {
    const element = sound.current;
    if (!element || !(total > 0)) return;
    element.currentTime = Math.min(total, Math.max(0, part * total));
    setAt(element.currentTime);
  };
  const toggle = () => {
    const element = sound.current;
    if (!element) return;
    if (element.paused) void element.play().catch(() => setPlaying(false));
    else element.pause();
  };

  if (!address) return null;
  return (
    <div className={playing ? "player playing" : "player"} role="group" aria-label={name}>
      <audio
        ref={sound}
        className="sound"
        src={address}
        preload="metadata"
        onPlay={() => setPlaying(true)}
        onPause={() => setPlaying(false)}
        onEnded={() => {
          setPlaying(false);
          setAt(0);
        }}
        onTimeUpdate={(event) => setAt(event.currentTarget.currentTime)}
        onLoadedMetadata={(event) => setLength(event.currentTarget.duration)}
        onDurationChange={(event) => setLength(event.currentTarget.duration)}
      />
      <button className="play" onClick={toggle} aria-label={playing ? "Pause" : "Play"}>
        <svg viewBox="0 0 24 24" aria-hidden="true">
          {playing ? <path d="M7 5h3v14H7zM14 5h3v14h-3z" /> : <path d="M8 5l11 7-11 7z" />}
        </svg>
      </button>
      <div
        className="bars"
        role="slider"
        tabIndex={0}
        aria-label="Position"
        aria-valuemin={0}
        aria-valuemax={Math.round(total)}
        aria-valuenow={Math.round(at)}
        aria-valuetext={`${clock(at)} of ${clock(total)}`}
        onClick={(event) => {
          const box = event.currentTarget.getBoundingClientRect();
          seek((event.clientX - box.left) / box.width);
        }}
        onKeyDown={(event) => {
          if (event.key === "ArrowRight" || event.key === "ArrowLeft") {
            event.preventDefault();
            seek((at + (event.key === "ArrowRight" ? 2 : -2)) / (total || 1));
          } else if (event.key === " " || event.key === "Enter") {
            event.preventDefault();
            toggle();
          }
        }}
      >
        {peaks.map((peak, bar) => (
          <span key={bar} className={bar / BARS < done ? "bar on" : "bar"} style={{ height: `${Math.round(peak * 100)}%`, ["--i" as string]: bar }} />
        ))}
      </div>
      <span className="time mono">{clock(at)} / {clock(total)}</span>
    </div>
  );
}

/** A received picture or recording. It is opened only when the person asks for it. */
export function Received({ person, message, name }: { person: string; message: string; name: string }) {
  const [blob, setBlob] = useState<Blob>();
  const [error, setError] = useState<string>();
  const [busy, setBusy] = useState(false);
  const sound = SOUND.test(name);
  const address = useAddress(sound ? undefined : blob);

  async function show() {
    setBusy(true);
    setError(undefined);
    try {
      const [type, content] = await api.picture(person, message);
      setBlob(new Blob([Uint8Array.from(atob(content), (c) => c.charCodeAt(0))], { type }));
    } catch (code) {
      setError(errorMessage(code));
    }
    setBusy(false);
  }

  return (
    <>
      {sound && blob && <Sound blob={blob} name={name} />}
      {address && <img className="picture" src={address} alt={name} onError={() => setError("This picture can't be shown. You can still save it.")} />}
      <button disabled={busy} onClick={() => (blob ? setBlob(undefined) : void show())}>
        {busy ? "Opening…" : sound ? (blob ? "Close" : "Listen") : blob ? "Hide picture" : "Show picture"}
      </button>
      {error && <p role="alert">{error}</p>}
    </>
  );
}
