import { useEffect, useState } from "react";
import { maskSpoilers } from "./Spoiler";
import { api, errorMessage, type Found, type Snapshot } from "./api";

const WAIT_MS = 250;
/** How much is shown before the words that were found. */
const BEFORE = 24;

/** The words, with a little of the text around them. */
function Part({ text, words }: { text: string; words: string }) {
  const at = text.toLowerCase().indexOf(words.toLowerCase());
  if (at < 0) return text;
  const from = at > BEFORE + 8 ? at - BEFORE : 0;
  return (
    <>
      {from > 0 && "…"}
      {text.slice(from, at)}
      <mark>{text.slice(at, at + words.length)}</mark>
      {text.slice(at + words.length)}
    </>
  );
}

/** What was found in names and messages. */
export function Results(props: { words: string; snapshot: Snapshot; open: (chat: string, message?: string) => void }) {
  const { words, snapshot } = props;
  const [found, setFound] = useState<Found[]>();
  const [error, setError] = useState<string>();

  useEffect(() => {
    let current = true;
    const timer = setTimeout(() => {
      api.search(words).then(
        (list) => current && (setFound(list), setError(undefined)),
        (code) => current && setError(errorMessage(code)),
      );
    }, WAIT_MS);
    return () => {
      current = false;
      clearTimeout(timer);
    };
  }, [words]);

  const chats = [
    ...snapshot.conversations.map(({ id, username }) => ({ id, name: username })),
    ...snapshot.groups.map(({ id, name }) => ({ id, name })),
  ];
  const names = chats.filter(({ name }) => name.toLowerCase().includes(words.toLowerCase()));
  const known = new Set(snapshot.conversations.filter(({ relationship }) => relationship === "added").map(({ id }) => id));
  const strangers = snapshot.nearby.filter(
    ({ id, username, short_code }) =>
      !known.has(id) && (username.toLowerCase().includes(words.toLowerCase()) || short_code.toLowerCase().includes(words.toLowerCase())),
  );
  const messages = (found ?? []).flatMap((item) => {
    const chat = chats.find(({ id }) => id === item.chat);
    return chat ? [{ ...item, name: chat.name }] : [];
  });
  return (
    <>
      {strangers.map(({ id, username, short_code }) => (
        <li key={`near-${id}`} className="stranger">
          <span className="name wide">
            <span><Part text={username} words={words} /></span>
            <span className="muted mono">{short_code} · nearby, not added</span>
          </span>
          <button
            aria-label={`Add ${username}`}
            onClick={() => void api.addContact(id).then(() => props.open(id), (code) => setError(errorMessage(code)))}
          >
            Add
          </button>
        </li>
      ))}
      {names.map(({ id, name }) => (
        <li key={id}>
          <button onClick={() => props.open(id)}><span className="name wide"><span><Part text={name} words={words} /></span></span></button>
        </li>
      ))}
      {messages.map((item) => (
        <li key={`${item.chat}${item.outgoing}${item.message}`}>
          <button onClick={() => props.open(item.chat, item.message)}>
            <span className="name wide">
              <span>{item.outgoing ? `You to ${item.name}` : item.name}</span>
              <time className="muted">{new Date(item.created_at_ms).toLocaleDateString([], { day: "numeric", month: "short" })}</time>
            </span>
            <span className="muted preview wide"><Part text={maskSpoilers(item.text)} words={words} /></span>
          </button>
        </li>
      ))}
      <li className="muted" role="status">
        {error ?? (!found ? "Searching…" : strangers.length + names.length + messages.length === 0 ? `Nothing found for “${words}”.` : "")}
      </li>
    </>
  );
}
