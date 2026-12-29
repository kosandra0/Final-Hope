import { useEffect, useRef, useState } from "react";
// The changelog the releases are made from, built into the app: nothing is fetched.
import changelog from "../../../CHANGELOG.md?raw";

export type Platform = "windows" | "android";
export type Release = {
  version: string;
  date: string;
  changes: { kind: "new" | "fixed" | "other"; text: string; only?: Platform }[];
};

/** Reads "## 1.3.1 (2026-12-21)" headings and "- New: …" lines; "- [Windows] …" or "- [Android] …" is about one app. */
export function readChangelog(text: string): Release[] {
  const releases: Release[] = [];
  for (const line of text.split(/\r?\n/)) {
    const heading = /^## (\S+) \(([^)]+)\)/.exec(line);
    if (heading) {
      releases.push({ version: heading[1]!, date: heading[2]!, changes: [] });
      continue;
    }
    const item = /^- (.+)/.exec(line);
    const release = releases.at(-1);
    if (!item || !release) continue;
    const tag = /^\[(Windows|Android)\] /i.exec(item[1]!);
    const body = tag ? item[1]!.slice(tag[0].length) : item[1]!;
    const kind = /^New: /i.test(body) ? "new" : /^Fixed: /i.test(body) ? "fixed" : "other";
    const change: Release["changes"][number] = { kind, text: body.replace(/^(New|Fixed): /i, "") };
    if (tag) change.only = tag[1]!.toLowerCase() as Platform;
    release.changes.push(change);
  }
  return releases;
}

/** Each app lists only its own changes and the shared ones, never the other app's. */
export function forPlatform(releases: Release[], platform: Platform): Release[] {
  return releases
    .map((release) => ({ ...release, changes: release.changes.filter((change) => !change.only || change.only === platform) }))
    .filter((release) => release.changes.length > 0);
}

const PLATFORM: Platform = /Android/.test(navigator.userAgent) ? "android" : "windows";
const RELEASES = forPlatform(readChangelog(changelog), PLATFORM);
const SEEN = "finalhope-log-seen";
const KIND = { new: "New", fixed: "Fixed", other: "Changed" } as const;

/** The update log: an icon that opens every version's changes. A dot marks a version not opened yet. */
export function UpdateLog({ version }: { version: string }) {
  const [open, setOpen] = useState(false);
  const [seen, setSeen] = useState(() => localStorage.getItem(SEEN));
  const opener = useRef<HTMLButtonElement>(null);
  const heading = useRef<HTMLHeadingElement>(null);
  const fresh = seen !== version;

  useEffect(() => {
    if (!open) return;
    heading.current?.focus();
    localStorage.setItem(SEEN, version);
    setSeen(version);
    const onKey = (event: KeyboardEvent) => event.key === "Escape" && close();
    addEventListener("keydown", onKey);
    return () => removeEventListener("keydown", onKey);
  }, [open, version]);

  function close() {
    setOpen(false);
    opener.current?.focus();
  }

  return (
    <>
      <button
        ref={opener}
        type="button"
        className="log-button"
        aria-label={fresh ? "What's new (not read yet)" : "What's new"}
        aria-haspopup="dialog"
        onClick={() => setOpen(true)}
      >
        <svg viewBox="0 0 24 24" width="18" height="18" aria-hidden="true" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round">
          <path d="M5 4h11l3 3v13H5z" />
          <path d="M8.5 10h7M8.5 13.5h7M8.5 17h4" />
        </svg>
        {fresh && <span className="log-dot" aria-hidden="true" />}
      </button>
      {open && (
        <div className="log-layer" onClick={(event) => event.target === event.currentTarget && close()}>
          <section className="log-panel" role="dialog" aria-modal="true" aria-labelledby="log-title">
            <header>
              <h2 id="log-title" ref={heading} tabIndex={-1}>
                What's new
              </h2>
              <button type="button" onClick={close}>
                Close
              </button>
            </header>
            <p className="muted">You have version {version}. Every change, newest first.</p>
            {RELEASES.map((release) => (
              <article key={release.version} className={release.version === version ? "current" : undefined}>
                <h3>
                  {release.version}
                  <span className="muted"> {release.date}</span>
                  {release.version === version && <span className="log-here">This version</span>}
                </h3>
                <ul>
                  {release.changes.map((change, index) => (
                    <li key={index} data-kind={change.kind}>
                      <span className="log-kind">{KIND[change.kind]}</span> {change.text}
                    </li>
                  ))}
                </ul>
              </article>
            ))}
          </section>
        </div>
      )}
    </>
  );
}
