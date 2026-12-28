import { useEffect, useState } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";

/** Windows draws no frame of its own (tauri.conf.json, "decorations": false): this bar replaces it. */
export const framed = () => /Windows NT/.test(navigator.userAgent);

/**
 * The window's own title bar: close, minimise and maximise as small rings in the look's colours,
 * whose symbols show on hover or focus. Dragging the bar moves the window; a double click maximises.
 * Closing goes through the same path as before, so "Keep running in the tray" still applies.
 */
export function TitleBar() {
  const [maximised, setMaximised] = useState(false);
  useEffect(() => {
    const window = getCurrentWindow();
    let stop: (() => void) | undefined;
    const update = () =>
      void window.isMaximized().then((now) => {
        setMaximised(now);
        document.documentElement.toggleAttribute("data-maximised", now);
      }, () => undefined);
    update();
    void window.onResized(update).then((unlisten) => (stop = unlisten), () => undefined);
    return () => stop?.();
  }, []);
  const window = () => getCurrentWindow();
  return (
    <header className="titlebar" data-tauri-drag-region onDoubleClick={() => void window().toggleMaximize()}>
      <div className="lights">
        <button type="button" className="light close" aria-label="Close" onClick={() => void window().close()}>
          <svg viewBox="0 0 10 10" aria-hidden="true">
            <path d="M3 3l4 4M7 3l-4 4" />
          </svg>
        </button>
        <button type="button" className="light minimise" aria-label="Minimise" onClick={() => void window().minimize()}>
          <svg viewBox="0 0 10 10" aria-hidden="true">
            <path d="M2.8 5h4.4" />
          </svg>
        </button>
        <button
          type="button"
          className="light maximise"
          aria-label={maximised ? "Restore" : "Maximise"}
          onClick={() => void window().toggleMaximize()}
        >
          <svg viewBox="0 0 10 10" aria-hidden="true">
            {maximised ? <path d="M3.4 6.6V3.4h3.2M6.6 3.4v3.2H3.4" /> : <path d="M3 7l4-4M4.2 3H7v2.8" />}
          </svg>
        </button>
      </div>
      <p className="titlebar-name" data-tauri-drag-region>
        FINAL-HOPE
      </p>
    </header>
  );
}
