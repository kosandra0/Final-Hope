import { type ReactNode, useState } from "react";

/**
 * A message that shows what can be done with it after a click or tap, or with
 * the Enter key. Marking its text with the mouse does not count as a click.
 */
export function Bubble(props: { className?: string; copy?: string; onDelete: () => void; children: ReactNode }) {
  const [open, setOpen] = useState(false);
  const [copied, setCopied] = useState("");
  return (
    <>
      <div
        className={["bubble", props.className].filter(Boolean).join(" ")}
        role="button"
        tabIndex={0}
        aria-expanded={open}
        onClick={() => {
          if (!getSelection()?.toString()) setOpen(!open);
        }}
        onKeyDown={(event) => {
          if (event.key !== "Enter" && event.key !== " ") return;
          event.preventDefault();
          setOpen(!open);
        }}
      >
        {props.children}
      </div>
      {open && (
        <div className="actions">
          {props.copy && (
            <button
              onClick={() =>
                void navigator.clipboard.writeText(props.copy!).then(
                  () => setCopied("Copied"),
                  () => setCopied("Couldn't copy"),
                )
              }
            >
              Copy
            </button>
          )}
          <button onClick={props.onDelete}>Delete from this device</button>
          <span role="status">{copied}</span>
        </div>
      )}
    </>
  );
}
