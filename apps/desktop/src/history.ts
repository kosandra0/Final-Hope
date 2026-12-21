import { type RefObject, useEffect, useLayoutEffect, useRef, useState } from "react";
import { errorMessage } from "./api";
import { useVisible } from "./visible";

const STEP = 200;
/** Someone this close to the end is following the conversation. */
const NEAR_PX = 120;

/**
 * The newest messages of a conversation, and older ones on request. `find` is
 * the ID of a message to show: older ones are loaded until it is there.
 */
export function useHistory<T extends { id: string; outgoing: boolean }>(props: {
  load: (limit: number) => Promise<T[]>;
  /** Loads again whenever this changes. */
  after: unknown;
  find: string | undefined;
  log: RefObject<HTMLElement | null>;
  onError: (message: string) => void;
}) {
  const { after, find, log } = props;
  const [messages, setMessages] = useState<T[]>([]);
  const [loaded, setLoaded] = useState(false);
  const [limit, setLimit] = useState(STEP);
  const visible = useVisible();
  const now = useRef(props);
  now.current = props;
  /** How far the view was from the end when older messages were asked for. */
  const keep = useRef<number>(undefined);
  const shown = useRef<string>(undefined);
  const height = useRef(0);
  const more = messages.length >= limit;

  // Every change in the app brings a new snapshot, so this also runs for new messages.
  useEffect(() => {
    if (!visible) return;
    let current = true;
    now.current.load(limit).then(
      (list) => {
        if (!current) return;
        setMessages(list);
        setLoaded(true);
      },
      (code) => current && now.current.onError(errorMessage(code)),
    );
    return () => {
      current = false;
    };
  }, [after, limit, visible]);

  const last = messages.at(-1)?.id;
  const own = messages.at(-1)?.outgoing;
  useLayoutEffect(() => {
    const box = log.current;
    if (!box || !last) return;
    const following = height.current - box.clientHeight - box.scrollTop < NEAR_PX;
    height.current = box.scrollHeight;
    if (find && shown.current !== find) {
      const item = box.querySelector(`[data-id="${CSS.escape(find)}"]`);
      if (item) {
        shown.current = find;
        item.scrollIntoView?.({ block: "center" });
      } else if (messages.length >= limit) setLimit(limit + STEP * 5);
      return;
    }
    if (keep.current !== undefined) {
      box.scrollTop = box.scrollHeight - keep.current;
      keep.current = undefined;
    } else if (following || own) box.scrollTop = box.scrollHeight;
  }, [last, own, messages.length, find, limit, log]);

  return {
    messages,
    /** Whether the messages have been loaded at least once. */
    loaded,
    /** Set if there may be older messages. */
    earlier: more
      ? () => {
          keep.current = (log.current?.scrollHeight ?? 0) - (log.current?.scrollTop ?? 0);
          setLimit(limit + STEP);
        }
      : undefined,
  };
}
