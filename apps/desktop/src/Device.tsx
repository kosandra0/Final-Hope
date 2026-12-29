import { useCallback, useEffect, useState } from "react";
import { api, errorMessage, type SystemOptions, type Update } from "./api";
import { listen } from "@tauri-apps/api/event";

/** Notifications and battery on Android; starting with Windows and the tray on a PC. */
export function DeviceOptions() {
  const [options, setOptions] = useState<SystemOptions>();
  const [error, setError] = useState<string>();
  const refresh = useCallback(() => {
    api.systemOptions().then(setOptions, () => setOptions(undefined));
  }, []);
  useEffect(() => {
    refresh();
    // Coming back from Android's settings screens changes the answers.
    addEventListener("focus", refresh);
    document.addEventListener("visibilitychange", refresh);
    return () => {
      removeEventListener("focus", refresh);
      document.removeEventListener("visibilitychange", refresh);
    };
  }, [refresh]);
  if (!options) return null;
  const act = (work: Promise<void>) => {
    setError(undefined);
    work.then(refresh, (code) => setError(errorMessage(code)));
  };
  const phone = options.notifications !== null || options.unrestricted !== null;
  const pc = options.starts_with_windows !== null || options.stays_in_tray !== null;
  if (!phone && !pc) return null;
  return (
    <section aria-labelledby="device">
      <h2 id="device">This device</h2>
      {options.notifications !== null && (
        <div className="system-row">
          <div>
            <b>Notifications</b>
            <p className={options.notifications ? "ok" : "warning"}>
              {options.notifications ? "On: new messages are announced while the app is closed." : "Off: you won't hear about new messages while the app is closed."}
            </p>
          </div>
          <button onClick={() => act(api.openSystem("notifications"))}>{options.notifications ? "Change" : "Turn on"}</button>
        </div>
      )}
      {options.unrestricted !== null && (
        <div className="system-row">
          <div>
            <b>Battery limits</b>
            <p className={options.unrestricted ? "ok" : "warning"}>
              {options.unrestricted
                ? "Lifted: the phone lets the app keep running."
                : "On: the phone may stop the app after you swipe it away. Lift them so messages keep arriving."}
            </p>
          </div>
          {!options.unrestricted && <button onClick={() => act(api.openSystem("battery"))}>Lift limits</button>}
        </div>
      )}
      {options.starts_with_windows !== null && (
        <label className="check">
          <input
            type="checkbox"
            checked={options.starts_with_windows}
            onChange={(event) => act(api.setStartsWithWindows(event.target.checked))}
          />
          Start with Windows
        </label>
      )}
      {options.stays_in_tray !== null && (
        <label className="check">
          <input type="checkbox" checked={options.stays_in_tray} onChange={(event) => act(api.setStaysInTray(event.target.checked))} />
          Keep running in the tray when the window is closed
        </label>
      )}
      {pc && (
        <p className="muted">
          With both on, the app starts quietly in the tray when you sign in, and messages reach you all day. Quit it from
          the tray icon.
        </p>
      )}
      {error && <p role="alert">{error}</p>}
    </section>
  );
}

const megabytes = (bytes: number) => `${(bytes / 1024 / 1024).toFixed(1)} MB`;

/** Looks for a newer version only when asked, or once a day if the person allows it. */
export function Updates({ version }: { version: string }) {
  const [automatic, setAutomatic] = useState<boolean | null>(null);
  const [found, setFound] = useState<Update>();
  const [state, setState] = useState("");
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    api.systemOptions().then((options) => setAutomatic(options.checks_updates), () => setAutomatic(null));
    const stop = listen<Update>("update", (event) => setFound(event.payload));
    return () => void stop.then((unlisten) => unlisten()).catch(() => {});
  }, []);
  async function check() {
    setBusy(true);
    setState("Asking GitHub…");
    try {
      const update = await api.checkUpdate();
      setFound(update);
      setState(update.newer ? "" : `You have the newest version, ${version}.`);
    } catch (code) {
      setState(errorMessage(code));
    }
    setBusy(false);
  }
  async function install(update: Update) {
    if (!update.file) return;
    setBusy(true);
    setState(`Downloading ${megabytes(update.file.size)} and checking it…`);
    try {
      await api.installUpdate(update.file);
      setState("Checked. The installer is open: follow its steps.");
    } catch (code) {
      setState(errorMessage(code));
    }
    setBusy(false);
  }
  return (
    <section aria-labelledby="updates">
      <h2 id="updates">Updates</h2>
      <p className="muted">This is version {version}. FINAL-HOPE asks GitHub for the newest version number when it opens and every few hours, and sends nothing about you. A new version must be installed to keep using the app.</p>
      {found?.newer && (
        <div className="system-row update-ready">
          <div>
            <b>Version {found.version} is ready</b>
            <p className="ok">{found.file ? `${megabytes(found.file.size)}, checked against GitHub's SHA-256 before it is opened.` : "Download it from the website."}</p>
          </div>
          {found.file && (
            <button className="main" disabled={busy} onClick={() => void install(found)}>
              Install
            </button>
          )}
        </div>
      )}
      <button disabled={busy} onClick={() => void check()}>
        Check for updates
      </button>
      {automatic !== null && (
        <label className="check">
          <input
            type="checkbox"
            checked={automatic}
            onChange={(event) => {
              const on = event.target.checked;
              api.setChecksUpdates(on).then(() => setAutomatic(on), (code) => setState(errorMessage(code)));
            }}
          />
          Check by itself once a day and tell me
        </label>
      )}
      <p role="status">{state}</p>
    </section>
  );
}
