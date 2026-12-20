import { useEffect, useState } from "react";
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

export function Sound({ blob, name }: { blob: Blob; name: string }) {
  const address = useAddress(blob);
  return address ? <audio className="sound" controls src={address} aria-label={name} /> : null;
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
