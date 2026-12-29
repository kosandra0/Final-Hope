import { useEffect, useState } from "react";
import { api, errorMessage, type Update } from "./api";
import { forPlatform, type Platform, readChangelog } from "./UpdateLog";

/** The newer version found last, kept so the window is back at the next start even without internet. */
export const PENDING = "fh-update-pending";
/** How often a running app asks GitHub again. */
export const RECHECK_MS = 6 * 60 * 60 * 1000;

/** "1.10.0" is newer than "1.9.9". Anything that is not three numbers is never newer. */
export function isNewer(found: string, mine: string): boolean {
  const parts = (text: string) => (/^v?(\d+)\.(\d+)\.(\d+)$/.exec(text.trim()) ?? []).slice(1).map(Number);
  const [a, b] = [parts(found), parts(mine)];
  if (a.length !== 3 || b.length !== 3) return false;
  for (let i = 0; i < 3; i++) if (a[i] !== b[i]) return a[i]! > b[i]!;
  return false;
}

function stored(mine: string): Update | undefined {
  try {
    const update = JSON.parse(localStorage.getItem(PENDING) ?? "null") as Update | null;
    if (update && isNewer(update.version, mine)) return update;
    localStorage.removeItem(PENDING);
  } catch {
    localStorage.removeItem(PENDING);
  }
  return undefined;
}

const PLATFORM: Platform = /Android/.test(navigator.userAgent) ? "android" : "windows";

/** The release's notes for this app only, read like the changelog ("- [Windows] Fixed: …"). */
export function notesFor(update: Update, platform: Platform = PLATFORM) {
  const releases = forPlatform(readChangelog(`## ${update.version} (new)\n${update.notes ?? ""}`), platform);
  return releases[0]?.changes ?? [];
}

/**
 * When a newer version exists, a window over the whole app that can't be closed: the only way on is
 * Install. It asks GitHub at start, every RECHECK_MS and when the internet comes back; a failed check
 * changes nothing. It goes away once the app is the new version (or newer). Emergency alerts always work:
 * on the Emergency screen it becomes a bar at the top, still with Install and no way to close it.
 */
export function ForceUpdate({ version, emergency = false, openEmergency }: { version: string; emergency?: boolean; openEmergency?: () => void }) {
  const [update, setUpdate] = useState<Update | undefined>(() => stored(version));
  const [state, setState] = useState("");
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    let alive = true;
    const ask = () =>
      api.checkUpdate().then(
        (found) => {
          if (!alive || !found) return;
          if (found.newer && isNewer(found.version, version)) {
            localStorage.setItem(PENDING, JSON.stringify(found));
            setUpdate(found);
          } else {
            localStorage.removeItem(PENDING);
            setUpdate(undefined);
          }
        },
        () => {},
      );
    void ask();
    const timer = setInterval(() => void ask(), RECHECK_MS);
    addEventListener("online", ask);
    return () => {
      alive = false;
      clearInterval(timer);
      removeEventListener("online", ask);
    };
  }, [version]);

  // Escape and the back button don't close it.
  useEffect(() => {
    if (!update || emergency) return;
    const hold = (event: KeyboardEvent) => event.key === "Escape" && event.preventDefault();
    addEventListener("keydown", hold, true);
    return () => removeEventListener("keydown", hold, true);
  }, [update, emergency]);

  if (!update) return null;
  const notes = notesFor(update);

  async function install() {
    if (!update?.file) return;
    setBusy(true);
    setState("Downloading and checking it against GitHub's fingerprint…");
    try {
      await api.installUpdate();
      setState(PLATFORM === "android" ? "Checked. Android's installer is open: tap Install." : "Checked. The installer is open and FINAL-HOPE will restart as the new version.");
    } catch (code) {
      setState(errorMessage(code));
    }
    setBusy(false);
  }

  if (emergency) {
    return (
      <div className="force-bar" role="region" aria-label="New version">
        <span>Version {update.version} is here. Install it after your alert.</span>
        {update.file && (
          <button className="main" disabled={busy} onClick={() => void install()}>
            Install {update.version}
          </button>
        )}
        <span role="status" className="muted">{state}</span>
      </div>
    );
  }

  return (
    <div className="force-update">
      <section role="alertdialog" aria-modal="true" aria-labelledby="force-title" aria-describedby="force-text">
        <div className="force-emblem" aria-hidden="true"><span /><span /></div>
        <h2 id="force-title">Version {update.version} is here</h2>
        <p id="force-text">
          You have {version}. Install the new version to keep using FINAL-HOPE. Your messages, contacts and settings stay
          as they are.
        </p>
        {notes.length > 0 && (
          <>
            <h3>What's in it</h3>
            <ul className="force-notes">
              {notes.map((change, index) => (
                <li key={index} data-kind={change.kind}>{change.text}</li>
              ))}
            </ul>
          </>
        )}
        {update.file ? (
          <button className="main" disabled={busy} onClick={() => void install()} autoFocus>
            Install {update.version}
          </button>
        ) : (
          <p className="error">This release has no file for this device yet. Get it from the website: kosandra0.github.io/Final-Hope</p>
        )}
        {openEmergency && (
          <button className="force-emergency" onClick={openEmergency}>
            Send an emergency alert first
          </button>
        )}
        <p role="status" className="muted">{state}</p>
      </section>
    </div>
  );
}
