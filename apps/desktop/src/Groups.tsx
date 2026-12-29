import { type FormEvent, Fragment, useRef, useState } from "react";
import { MessageText } from "./Spoiler";
import { stillMotion } from "./Motion";
import { GroupSheet } from "./Profile";
import { Icon } from "./Icon";
import { Bubble } from "./Bubble";
import { useFresh } from "./Effects";
import { useHistory } from "./history";
import { FileCard, SendFile } from "./Files";
import { DayLine, DeleteMessages, MessageForm, MuteButton, sendVoice, STATES } from "./Messages";
import { api, errorMessage, type Group, type GroupMessage, type Message, type Snapshot } from "./api";

/** What a group's status means for the person using this device. */
export const GROUP_STATUS: Record<Group["status"], string> = {
  invited: "You are invited",
  joining: "Waiting for the owner's device to confirm",
  member: "",
  left: "You left",
  removed: "You are no longer in this group",
};

export function NewGroup(props: {
  snapshot: Snapshot;
  close: () => void;
  onCreated: (id: string, snapshot: Snapshot) => void;
}) {
  const people = props.snapshot.conversations.filter(({ relationship }) => relationship === "added");
  const [name, setName] = useState("");
  const [chosen, setChosen] = useState<string[]>([]);
  const [filter, setFilter] = useState("");
  const shown = people.filter(({ username }) => username.toLowerCase().includes(filter.trim().toLowerCase()));
  const [error, setError] = useState<string>();
  const [busy, setBusy] = useState(false);

  async function onSubmit(event: FormEvent) {
    event.preventDefault();
    setBusy(true);
    setError(undefined);
    try {
      const id = await api.createGroup(name, chosen);
      props.onCreated(id, await api.load());
    } catch (code) {
      setError(errorMessage(code));
      setBusy(false);
    }
  }

  return (
    <section className="chat" aria-label="New group">
      <header>
        <button className="back" onClick={props.close}><Icon name="back" /><span>Back</span></button>
        <h2>New group</h2>
      </header>
      <form className="stacked" onSubmit={onSubmit}>
        <label htmlFor="group-name">Name of the group</label>
        <input id="group-name" value={name} maxLength={40} autoComplete="off" onChange={(event) => setName(event.target.value)} />
        <fieldset>
          <legend>Invite</legend>
          {people.length === 0 && <p className="muted">You have no contacts yet. Add someone from the dashboard first.</p>}
          {people.length > 0 && (
            <input
              type="search"
              aria-label="Find people to invite"
              placeholder="Find people"
              value={filter}
              autoComplete="off"
              onChange={(event) => setFilter(event.target.value)}
            />
          )}
          {people.length > 0 && shown.length === 0 && <p className="muted">Nobody called "{filter.trim()}" among your contacts.</p>}
          {shown.map(({ id, username }) => (
            <label key={id} className="check">
              <input
                type="checkbox"
                checked={chosen.includes(id)}
                onChange={(event) => setChosen((old) => (event.target.checked ? [...old, id] : old.filter((other) => other !== id)))}
              />
              {username}
            </label>
          ))}
        </fieldset>
        <p className="muted">
          Everyone in the group can see its name and who is in it. Only you can invite or remove people. Members must
          have added each other as contacts to get each other's messages.
        </p>
        <p className="error" role="alert">{error}</p>
        <button type="submit" className="main" disabled={busy}>Create group</button>
      </form>
    </section>
  );
}

/** One line about how far a message has come, without claiming more than is known. */
function delivery(message: GroupMessage): string {
  const done = message.copies.filter(({ state }) => state === "delivered").length;
  return `Delivered to ${done} of ${message.copies.length}`;
}

const FILE_STATES: Record<string, string> = {
  received: "has all of it",
  declined: "declined it",
  cancelled: "no longer offered",
};

/** The same form as a message to one person, for showing its file. */
function single(message: GroupMessage): Message {
  const there = message.copies.some(({ state }) => state === "delivered");
  return { ...message, state: !message.outgoing || there ? "delivered" : "queued", alert: null, place: null };
}

function fileStatus(message: GroupMessage): string | undefined {
  if (!message.outgoing || message.file?.state === "cancelled") return undefined;
  const done = message.copies.filter(({ file }) => file === "received").length;
  return `${done} of ${message.copies.length} have all of it`;
}

export function GroupChat(props: {
  group: Group;
  /** A message to show first. */
  find: string | undefined;
  snapshot: Snapshot;
  close: () => void;
  onChange: (snapshot: Snapshot) => void;
}) {
  const { group, snapshot } = props;
  const [error, setError] = useState<string>();
  const [leaving, setLeaving] = useState(false);
  const [info, setInfo] = useState(false);
  const [picked, setPicked] = useState<File>();
  const log = useRef<HTMLOListElement>(null);
  const { messages, earlier, loaded } = useHistory({
    load: (limit) => api.groupMessages(group.id, limit),
    after: snapshot,
    find: props.find,
    log,
    onError: setError,
  });
  const fresh = useFresh(messages.map((message) => `${message.outgoing}${message.id}`), loaded);

  const run = (change: Promise<Snapshot>) => {
    setError(undefined);
    setLeaving(false);
    change.then(props.onChange, (code) => setError(errorMessage(code)));
  };

  const inside = group.status === "member";
  const typing = snapshot.nearby.filter((near) => near.typing_in === group.id).map(({ username }) => username);
  const others = group.members.filter(({ ourselves }) => !ourselves);
  const reachable = others.filter(({ joined, contact }) => joined && contact);
  const unreachable = others.filter(({ joined, contact }) => joined && !contact);
  const [filter, setFilter] = useState("");
  const allInvitable = snapshot.conversations.filter(
    ({ id, relationship }) => relationship === "added" && !group.members.some((member) => member.id === id),
  );
  const invitable = allInvitable.filter(({ username }) => username.toLowerCase().includes(filter.trim().toLowerCase()));

  return (
    <section className="chat" aria-label={`Group ${group.name}`}>
      <header>
        <button className="back" onClick={props.close}><Icon name="back" /><span>Back</span></button>
        <button type="button" className="who" aria-label={`About ${group.name}`} aria-haspopup="dialog" onClick={() => setInfo(true)}>
          <span className="avatar many" aria-hidden="true"><Icon name="group" /></span>
        </button>
        <div>
          <h2>
            <button type="button" className="who-name" aria-haspopup="dialog" onClick={() => setInfo(true)}>
              {group.name}
            </button>
          </h2>
          <p className="muted">
            <span role="status">{typing.length > 0 && `${typing.join(", ")} ${typing.length > 1 ? "are" : "is"} typing…`}</span>
            {typing.length === 0 && (GROUP_STATUS[group.status] || `${group.members.filter(({ joined }) => joined).length} in the group`)}
          </p>
        </div>
      </header>
      {info && <GroupSheet group={group} snapshot={snapshot} onClose={() => setInfo(false)} />}
      {group.status === "invited" && (
        <div>
          <p>
            {group.owner} invites you to this group. If you join, the others in it can see that you are there.
          </p>
          <div className="actions">
            <button className="main" onClick={() => run(api.answerGroup(group.id, true))}>Join group</button>
            <button onClick={() => run(api.answerGroup(group.id, false))}>Decline</button>
          </div>
        </div>
      )}
      {group.members.length > 0 && group.status !== "left" && (
        <details>
          <summary>People in this group</summary>
          {group.owned && inside && allInvitable.length > 3 && (
            <input
              type="search"
              aria-label="Find contacts to invite"
              placeholder="Find contacts to invite"
              value={filter}
              autoComplete="off"
              onChange={(event) => setFilter(event.target.value)}
            />
          )}
          <ul className="people">
            {group.members.map((member) => (
              <li key={member.id}>
                <span>
                  {member.username}
                  {member.ourselves && " (you)"}{" "}
                  <span className="muted">
                    {[member.owner && "made this group", !member.joined && "invited", !member.contact && !member.ourselves && "not your contact"]
                      .filter(Boolean)
                      .join(", ")}
                  </span>
                </span>
                {group.owned && !member.ourselves && (
                  <button onClick={() => run(api.removeFromGroup(group.id, member.id))}>Remove {member.username}</button>
                )}
              </li>
            ))}
            {group.owned && inside && invitable.map(({ id, username }) => (
              <li key={id}>
                <span className="muted">{username}</span>
                <button onClick={() => run(api.inviteToGroup(group.id, id))}>Invite {username}</button>
              </li>
            ))}
          </ul>
          {(inside || group.status === "joining") && (
            <div className="actions">
              <MuteButton muted={group.muted} onChange={(muted) => run(api.setMuted(group.id, muted))} />
              {leaving ? (
                <>
                  <button onClick={() => run(api.answerGroup(group.id, false))}>
                    {group.owned ? "Close it for everyone" : "Leave now"}
                  </button>
                  <button onClick={() => setLeaving(false)}>Stay</button>
                </>
              ) : (
                <button onClick={() => setLeaving(true)}>{group.owned ? "Close group" : "Leave group"}</button>
              )}
            </div>
          )}
        </details>
      )}
      {(messages.length > 0 || group.status === "left" || group.status === "removed") && (
        <details>
          <summary>{group.status === "left" || group.status === "removed" ? "Delete group from this device" : "Delete messages"}</summary>
          <DeleteMessages others="Everyone else" onDelete={() => run(api.deleteMessages(group.id))} />
        </details>
      )}
      {inside && unreachable.length > 0 && (
        <p className="warning">
          {unreachable.map(({ username }) => username).join(", ")} won't get your messages, because you haven't added
          each other as contacts.
        </p>
      )}
      <ol className="log" aria-label="Messages" tabIndex={0} ref={log}>
        {earlier && <li className="first"><button onClick={earlier}>Show earlier messages</button></li>}
        {messages.map((message, index) => (
          <Fragment key={`${message.outgoing}${message.id}`}>
            <DayLine at={message.created_at_ms} before={messages[index - 1]?.created_at_ms} />
            <li
              data-id={message.id}
              className={
                [message.outgoing && "own", message.id === props.find && "found", fresh.has(`${message.outgoing}${message.id}`) && "fresh"]
                  .filter(Boolean)
                  .join(" ") || undefined
              }
            >
              {!message.outgoing && <span className="muted">{message.username}</span>}
              {message.file ? (
                <div className="bubble">
                  <FileCard
                    message={single(message)}
                    person={message.outgoing ? group.id : message.contact}
                    chat={group.id}
                    status={fileStatus(message)}
                    link={snapshot.nearby.find(({ id }) => id === message.contact)}
                    run={run}
                  />
                </div>
              ) : (
                <Bubble copy={message.text} onDelete={() => run(api.deleteMessage(group.id, message.id, message.outgoing))}>
                  <MessageText text={message.text} still={stillMotion(snapshot.reduced_motion)} />
                </Bubble>
              )}
              <span className="muted">
                {new Date(message.created_at_ms).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" })}
              </span>
              {message.outgoing && (
                <details className="copies">
                  <summary className="muted">{delivery(message)}</summary>
                  <ul>
                    {message.copies.map(({ username, state, file }, index) => (
                      <li key={index}>{username}: {(file && FILE_STATES[file]) || (STATES[state] ?? state)}</li>
                    ))}
                  </ul>
                </details>
              )}
            </li>
          </Fragment>
        ))}
      </ol>
      <p className="error" role="alert">{error}</p>
      {inside && reachable.length === 0 && <p className="muted">Nobody else has joined yet.</p>}
      {inside && reachable.length > 0 && (
        picked ? (
          <SendFile to="the group" id={group.id} initial={picked} onSent={() => api.load().then(props.onChange)} close={() => setPicked(undefined)} />
        ) : (
          <>
            <MessageForm
              send={(text) => api.sendGroupText(group.id, text)}
              onSent={props.onChange}
              onError={setError}
              onTyping={(now) => void api.typing(group.id, now).catch(() => undefined)}
              onAttach={(choice) => choice.kind === "file" && setPicked(choice.file)}
              places={false}
              voice={(file) => sendVoice(group.id, file).then(props.onChange)}
            />
          </>
        )
      )}
    </section>
  );
}
