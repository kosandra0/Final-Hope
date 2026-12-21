import { type ReactNode, useRef, useState } from "react";

/** How far, in pixels, a message is pulled to the right to answer it. */
const SWIPE_TO_REPLY = 60;

/**
 * A message that shows what can be done with it after a click or tap, or with
 * the Enter key. Marking its text with the mouse does not count as a click.
 */
export function Bubble(props: {
  className?: string;
  copy?: string;
  onDelete: () => void;
  /** Offers Reply, and answering by pulling the message to the right. */
  onReply?: () => void;
  children: ReactNode;
}) {
  const [open, setOpen] = useState(false);
  const [copied, setCopied] = useState("");
  const [pulled, setPulled] = useState(0);
  const swipe = useRef<{ pointer: number; x: number; y: number; sideways: boolean } | null>(null);
  const swiped = useRef(false);

  function release(x: number) {
    const done = swipe.current?.sideways && x - swipe.current.x >= SWIPE_TO_REPLY;
    swipe.current = null;
    setPulled(0);
    if (done) {
      swiped.current = true;
      props.onReply?.();
    }
  }

  return (
    <>
      <div
        className={["bubble", props.className].filter(Boolean).join(" ")}
        role="button"
        tabIndex={0}
        aria-expanded={open}
        style={pulled ? { transform: `translateX(${pulled}px)` } : undefined}
        onPointerDown={(event) => {
          if (!props.onReply || event.button > 0) return;
          swiped.current = false;
          swipe.current = { pointer: event.pointerId, x: event.clientX, y: event.clientY, sideways: false };
        }}
        onPointerMove={(event) => {
          const start = swipe.current;
          if (!start || start.pointer !== event.pointerId) return;
          const [across, down] = [event.clientX - start.x, event.clientY - start.y];
          if (!start.sideways) {
            // Mostly up or down: the person is scrolling.
            if (Math.abs(down) > 8 && Math.abs(down) > Math.abs(across)) {
              swipe.current = null;
              return;
            }
            if (across > 12) start.sideways = true;
          }
          if (start.sideways) setPulled(Math.max(0, Math.min(across, SWIPE_TO_REPLY + 30)));
        }}
        onPointerUp={(event) => release(event.clientX)}
        onPointerCancel={() => release(-Infinity)}
        onClick={() => {
          // The click that ends a swipe does not open the actions.
          if (swiped.current) {
            swiped.current = false;
            return;
          }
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
          {props.onReply && (
            <button
              onClick={() => {
                setOpen(false);
                props.onReply!();
              }}
            >
              Reply
            </button>
          )}
          <button onClick={props.onDelete}>Delete from this device</button>
          <span role="status">{copied}</span>
        </div>
      )}
    </>
  );
}
