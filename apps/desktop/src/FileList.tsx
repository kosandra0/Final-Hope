import { useEffect, useState } from "react";
import { Avatar } from "./Avatar";
import { FileCard, sizeText } from "./Files";
import { Icon } from "./Icon";
import { api, errorMessage, type FileList as List, type Snapshot } from "./api";
import { useVisible } from "./visible";

const WAITING = ["offered", "paused", "no_space", "failed"];

/** Files with all contacts: what moves or needs an answer comes first. */
export function FileList(props: { snapshot: Snapshot; close: () => void; onChange: (snapshot: Snapshot) => void }) {
  const { snapshot } = props;
  const [list, setList] = useState<List>();
  const [error, setError] = useState<string>();
  const visible = useVisible();

  useEffect(() => {
    if (!visible) return;
    let current = true;
    api.files().then(
      (next) => current && setList(next),
      (code) => current && setError(errorMessage(code)),
    );
    return () => {
      current = false;
    };
  }, [snapshot, visible]);

  const run = (change: Promise<Snapshot>) => {
    setError(undefined);
    change.then(props.onChange, (code) => setError(errorMessage(code)));
  };
  const files = list?.files ?? [];
  const state = (wanted: string[]) => files.filter(({ message }) => message.file && wanted.includes(message.file.state));
  const parts = [
    { title: "On the way", files: state(["getting"]) },
    { title: "Waiting", files: state(WAITING) },
    { title: "Finished", files: files.filter(({ message }) => message.file && !["getting", ...WAITING].includes(message.file.state)) },
  ];

  return (
    <section className="chat" aria-label="All files">
      <header>
        <button className="back" onClick={props.close}><Icon name="back" /><span>Back</span></button>
        <div>
          <h2>All files</h2>
          {list && <p className="muted">{sizeText(list.used)} of {sizeText(list.limit)} used on this device</p>}
        </div>
      </header>
      <p className="error" role="alert">{error}</p>
      <div className="log" tabIndex={0}>
        {list && files.length === 0 && <p className="first muted">No files yet. You can send one from a conversation.</p>}
        {parts.filter((part) => part.files.length > 0).map((part) => (
          <section key={part.title}>
            <h3>{part.title}</h3>
            <ul>
              {part.files.map(({ contact, chat, username, message }) => (
                <li key={`${contact}${message.outgoing}${message.id}`}>
                  <p className="who">
                    <Avatar id={contact} name={username} />
                    <span>{message.outgoing ? `To ${username}` : `From ${username}`}, {new Date(message.created_at_ms).toLocaleDateString()}</span>
                  </p>
                  <FileCard message={message} person={contact} chat={chat} link={snapshot.nearby.find(({ id }) => id === contact)} run={run} />
                </li>
              ))}
            </ul>
          </section>
        ))}
      </div>
    </section>
  );
}
