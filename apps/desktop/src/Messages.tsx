import { type FormEvent, Fragment, useEffect, useRef, useState } from "react";
import { MessageText, maskSpoilers } from "./Spoiler";
import { Avatar, OnlineText } from "./Avatar";
import { ALERTS } from "./Emergency";
import { FileCard, offer, SendFile } from "./Files";
import { GROUP_STATUS, GroupChat, NewGroup } from "./Groups";
import { Icon } from "./Icon";
import { collapseLive, LivePlaceNote, PlaceNote, SharePlace } from "./Location";
import { stopLive, useLiveShares } from "./live";
import { Bubble } from "./Bubble";
import { FileList } from "./FileList";
import { VoiceButton } from "./Recorder";
import { useFresh } from "./Effects";
import { Motion, stillMotion } from "./Motion";
import { useHistory } from "./history";
import { ROUTES } from "./routes";
import { ContactSheet } from "./Profile";
import { Results } from "./Search";
import { api, type Conversation, errorMessage, type Message, type Quote as QuoteOf, type Snapshot } from "./api";

/** Says only what is known. "Delivered" needs a receipt from the other person's device. */
export const STATES: Record<string, string> = {
  queued: "Waiting to connect",
  waiting_for_peer: "Waiting to connect",
  transmitting: "Sending",
  sent_to_peer: "Received by their device, not confirmed",
  relayed: "Carried by a contact, not delivered yet",
  delivered: "Delivered",
  failed_retryable: "Will try again",
  failed_permanent: "Not sent",
  expired: "Not confirmed before it expired",
  cancelled: "Cancelled",
};

/** The motion beside a message's state while it travels or after it failed. */
const MOTION_OF: Record<string, "relay" | "loss" | undefined> = {
  transmitting: "relay",
  failed_retryable: "loss",
  failed_permanent: "loss",
};
/** How long the verified and link-lost motions show. */
export const MOMENT_MS = 2200;

/**
 * A short motion when something changes in this chat: the person became verified, or the link to them
 * dropped. Nothing on opening the chat.
 */
export function useMoment(verified: boolean, linked: boolean): "granted" | "error" | undefined {
  const [moment, setMoment] = useState<"granted" | "error">();
  const before = useRef({ verified, linked });
  // Kept outside the effect, so a later change can't cancel the end of a motion that is showing.
  const timer = useRef<ReturnType<typeof setTimeout>>(undefined);
  useEffect(() => () => clearTimeout(timer.current), []);
  useEffect(() => {
    const was = before.current;
    before.current = { verified, linked };
    const next = !was.verified && verified ? "granted" : was.linked && !linked ? "error" : undefined;
    if (!next) return;
    setMoment(next);
    clearTimeout(timer.current);
    timer.current = setTimeout(() => setMoment(undefined), MOMENT_MS);
  }, [verified, linked]);
  return moment;
}

/** While someone writes, others are told this often. They forget it after 7 seconds. */
const TYPING_EVERY_MS = 4000;
/** While someone else writes, this looks again whether they stopped. */
const TYPING_CHECK_MS = 2000;

type Props = {
  snapshot: Snapshot;
  chat: string | undefined;
  setChat: (id: string | undefined) => void;
  onChange: (snapshot: Snapshot) => void;
};

export function Messages({ snapshot, chat, setChat, onChange }: Props) {
  const [panel, setPanel] = useState<"group" | "files">();
  const [words, setWords] = useState("");
  const [find, setFind] = useState<string>();
  const searching = words.trim();
  const open = snapshot.conversations.find(({ id }) => id === chat);
  const group = snapshot.groups.find(({ id }) => id === chat);
  const typing = (id: string) => snapshot.nearby.some((near) => near.id === id && near.typing);

  useEffect(() => {
    if (!snapshot.nearby.some((near) => near.typing || near.typing_in)) return;
    const timer = setTimeout(() => void api.load().then(onChange, () => undefined), TYPING_CHECK_MS);
    return () => clearTimeout(timer);
  }, [snapshot, onChange]);

  /** Whether their device is connected to this one now, over any route. */
  const online = (id: string) => snapshot.nearby.some((person) => person.id === id);
  const show = (id: string, message?: string) => {
    setPanel(undefined);
    setFind(message);
    setChat(id);
  };
  return (
    <div className={open || group || panel ? "messages open" : "messages"}>
      <div className="conversations">
      <input
        type="search"
        aria-label="Search names and messages"
        placeholder="Search"
        value={words}
        maxLength={100}
        autoComplete="off"
        onChange={(event) => setWords(event.target.value)}
      />
      <ul aria-label={searching ? "Search results" : "Conversations"}>
        {searching ? <Results words={searching} snapshot={snapshot} open={show} /> : <>
        <li>
          <button
            aria-current={panel === "group" ? "true" : undefined}
            onClick={() => {
              setChat(undefined);
              setPanel("group");
            }}
          >
            <Icon name="add" />
            <span>New group</span>
          </button>
        </li>
        <li>
          <button
            aria-current={panel === "files" ? "true" : undefined}
            onClick={() => {
              setChat(undefined);
              setPanel("files");
            }}
          >
            <Icon name="file" />
            <span>All files</span>
          </button>
        </li>
        {snapshot.groups.map((item) => (
          <li key={item.id}>
            <button aria-current={item.id === chat ? "true" : undefined} onClick={() => show(item.id)}>
              <span className="avatar many" aria-hidden="true"><Icon name="group" /></span>
              <span className="name">
                <span>{item.name}{item.muted && <Muted />}</span>
                {item.unread > 0 && <span className="badge" aria-label={`${item.unread} unread`}>{item.unread}</span>}
              </span>
              <span className="muted preview">{GROUP_STATUS[item.status] || (item.last_text && maskSpoilers(item.last_text)) || "Group"}</span>
            </button>
          </li>
        ))}
        {snapshot.conversations.length === 0 && (
          <li className="muted">No conversations yet. Add someone from the dashboard.</li>
        )}
        {snapshot.conversations.map((item) => (
          <li key={item.id}>
            <button aria-current={item.id === chat ? "true" : undefined} onClick={() => show(item.id)}>
              <Avatar id={item.id} name={item.username} picture={item.picture} online={online(item.id)} />
              <span className="name">
                <span>{item.username}<OnlineText online={online(item.id)} />{item.muted && <Muted />}</span>
                {item.unread > 0 && <span className="badge" aria-label={`${item.unread} unread`}>{item.unread}</span>}
              </span>
              <span className="muted preview">
                {typing(item.id) ? "Typing…" : item.relationship === "request" ? "Wants to message you" : item.relationship === "blocked" ? "Blocked" : ((item.last_file && `File: ${item.last_text}`) || (item.last_text && maskSpoilers(item.last_text)) || (item.last_alert && ALERTS[item.last_alert]) || (item.last_place && "Shared a place"))}
              </span>
            </button>
          </li>
        ))}
        </>}
      </ul>
      </div>
      {!open && !group && !panel && (
        <div className="nothing">
          <Icon name="Messages" />
          <p>Choose a conversation to read it here.</p>
        </div>
      )}
      {panel === "files" && <FileList snapshot={snapshot} close={() => setPanel(undefined)} onChange={onChange} />}
      {panel === "group" && (
        <NewGroup
          snapshot={snapshot}
          close={() => setPanel(undefined)}
          onCreated={(id, next) => {
            onChange(next);
            show(id);
          }}
        />
      )}
      {group && <GroupChat key={group.id + (find ?? "")} find={find} group={group} snapshot={snapshot} close={() => setChat(undefined)} onChange={onChange} />}
      {open && <Chat key={open.id + (find ?? "")} find={find} person={open} snapshot={snapshot} close={() => setChat(undefined)} onChange={onChange} />}
    </div>
  );
}

function Muted() {
  return <span className="quiet" role="img" aria-label="Muted"><Icon name="muted" /></span>;
}

export function MuteButton(props: { muted: boolean; onChange: (muted: boolean) => void }) {
  return (
    <button onClick={() => props.onChange(!props.muted)}>
      {props.muted ? "Allow notifications" : "Mute notifications"}
    </button>
  );
}

/** Says the day once, above the first message of that day. */
export function DayLine({ at, before }: { at: number; before: number | undefined }) {
  const day = (ms: number) => new Date(ms).toDateString();
  if (before !== undefined && day(before) === day(at)) return null;
  const text = day(at) === day(Date.now()) ? "Today" : new Date(at).toLocaleDateString([], { weekday: "long", day: "numeric", month: "long" });
  return <li className="day muted">{text}</li>;
}

/** Where a message is written. The text stays if it could not be sent. */
/** Offers a recording; errors come back as words to show. */
export async function sendVoice(to: string, file: File): Promise<Snapshot> {
  try {
    await offer(to, file, () => undefined, () => true);
  } catch (code) {
    throw errorMessage(code);
  }
  return api.load();
}

export type Attachment = { kind: "file"; file: File } | { kind: "place" };

/** The paper clip next to the message box: a picture from the gallery, any file, or a place. */
/** Phones get a menu with the gallery; a computer opens its file window straight away. */
const PHONE = /Android/.test(navigator.userAgent);

function Attach(props: { onChoose: (choice: Attachment) => void; places: boolean }) {
  const [open, setOpen] = useState(false);
  const gallery = useRef<HTMLInputElement>(null);
  const any = useRef<HTMLInputElement>(null);
  const button = useRef<HTMLButtonElement>(null);
  useEffect(() => {
    if (!open) return;
    const onKey = (event: KeyboardEvent) => {
      if (event.key !== "Escape") return;
      setOpen(false);
      button.current?.focus();
    };
    const away = (event: Event) => !(event.target as Element).closest?.(".attach") && setOpen(false);
    addEventListener("keydown", onKey);
    addEventListener("pointerdown", away);
    return () => {
      removeEventListener("keydown", onKey);
      removeEventListener("pointerdown", away);
    };
  }, [open]);
  const chosen = (input: HTMLInputElement) => {
    const file = input.files?.[0];
    input.value = "";
    if (file) props.onChoose({ kind: "file", file });
  };
  return (
    <div className="attach" data-open={open || undefined}>
      <button
        ref={button}
        type="button"
        className="round attach-button"
        aria-label="Attach"
        aria-haspopup={PHONE ? "menu" : undefined}
        aria-expanded={PHONE ? open : undefined}
        onClick={() => (PHONE ? setOpen(!open) : any.current?.click())}
      >
        <Icon name="file" />
      </button>
      {!PHONE && props.places && (
        <button type="button" className="round attach-button" aria-label="Share a place" onClick={() => props.onChoose({ kind: "place" })}>
          <Icon name="place" />
        </button>
      )}
      {open && (
        <div className="attach-menu" role="menu" aria-label="Attach">
          <button type="button" role="menuitem" onClick={() => { setOpen(false); gallery.current?.click(); }}>
            <Icon name="picture" /><span>Gallery</span>
          </button>
          <button type="button" role="menuitem" onClick={() => { setOpen(false); any.current?.click(); }}>
            <Icon name="document" /><span>File</span>
          </button>
          {props.places && (
            <button type="button" role="menuitem" onClick={() => { setOpen(false); props.onChoose({ kind: "place" }); }}>
              <Icon name="place" /><span>Place</span>
            </button>
          )}
        </div>
      )}
      <input ref={gallery} type="file" accept="image/*,video/*" hidden aria-label="Picture or video to send" onChange={(event) => chosen(event.currentTarget)} />
      <input ref={any} type="file" hidden aria-label="File to send" onChange={(event) => chosen(event.currentTarget)} />
    </div>
  );
}

export function MessageForm(props: {
  send: (text: string) => Promise<void>;
  onSent: (snapshot: Snapshot) => void;
  onError: (message: string | undefined) => void;
  /** Called again and again while the person writes, and once with `false` at the end. */
  onTyping?: (now: boolean) => void;
  /** The message being answered. */
  replying?: { to: string; text: string; cancel: () => void };
  /** The paper clip: a picture or file chosen, or a place to share. */
  onAttach?: (choice: Attachment) => void;
  /** Offer "Place" in the paper clip's menu. */
  places?: boolean;
  /** Sends a recorded voice note. Without it there is no microphone. */
  voice?: (file: File) => Promise<void>;
}) {
  const [text, setText] = useState("");
  const [recording, setRecording] = useState(false);
  const box = useRef<HTMLTextAreaElement>(null);
  const replyingTo = props.replying?.to;
  // Starting an answer puts the cursor where it is written.
  useEffect(() => {
    if (replyingTo) box.current?.focus();
  }, [replyingTo]);
  const told = useRef(0);
  const tell = useRef(props.onTyping);
  tell.current = props.onTyping;

  function typing(now: boolean) {
    if (now ? Date.now() - told.current < TYPING_EVERY_MS : !told.current) return;
    told.current = now ? Date.now() : 0;
    tell.current?.(now);
  }
  // Leaving the conversation ends it too.
  useEffect(() => () => {
    if (told.current) tell.current?.(false);
  }, []);

  async function onSubmit(event: FormEvent) {
    event.preventDefault();
    typing(false);
    props.onError(undefined);
    try {
      await props.send(text);
      setText("");
      props.onSent(await api.load());
    } catch (code) {
      props.onError(errorMessage(code));
    }
  }

  return (
    <form className="composer" data-recording={recording || undefined} onSubmit={onSubmit}>
      {props.replying && (
        <div className="replying">
          <span className="wide">
            <b>Replying to {props.replying.to}</b>
            <span className="muted">{props.replying.text || "A message"}</span>
          </span>
          <button type="button" aria-label="Don't reply" onClick={props.replying.cancel}><Icon name="close" /></button>
        </div>
      )}
      <div className="compose-row">
      {props.onAttach && !recording && <Attach onChoose={props.onAttach} places={props.places ?? true} />}
      <textarea
        ref={box}
        aria-label="Message"
        rows={1}
        placeholder="Write a message"
        value={text}
        onChange={(event) => {
          setText(event.target.value);
          typing(event.target.value !== "");
        }}
        onKeyDown={(event) => {
          const typingOnPhone = matchMedia("(pointer: coarse)").matches;
          if (event.key === "Enter" && !event.shiftKey && !event.nativeEvent.isComposing && !typingOnPhone) {
            event.preventDefault();
            event.currentTarget.form?.requestSubmit();
          }
        }}
      />
      {props.voice && text.trim() === "" ? (
        <VoiceButton send={props.voice} onError={props.onError} onActive={setRecording} />
      ) : (
        <button type="submit" className="main round send" aria-label="Send">
          <Icon name="send" />
        </button>
      )}
      </div>
    </form>
  );
}

/** Above an answer: the message it answers. Tapping it shows that message. */
function Quote(props: { quote: QuoteOf; person: string; onShow: () => void }) {
  const who = props.quote.outgoing ? "you" : props.person;
  const text = props.quote.text || "a message that isn't on this device any more";
  return (
    <button className="quote" aria-label={`Answers ${who}: ${text}`} onClick={props.onShow}>
      <b>{props.quote.outgoing ? "You" : props.person}</b>
      <span>{text}</span>
    </button>
  );
}

/** Deleting asks first, and says what it does not do. */
export function DeleteMessages(props: { others: string; onDelete: () => void }) {
  const [asking, setAsking] = useState(false);
  if (!asking) return <button onClick={() => setAsking(true)}>Delete messages</button>;
  return (
    <div>
      <p>
        Delete all messages here from this device? This can't be undone. {props.others} keeps any copies already
        delivered. Messages that are still waiting are not sent any more.
      </p>
      <div className="actions">
        <button
          onClick={() => {
            setAsking(false);
            props.onDelete();
          }}
        >
          Delete now
        </button>
        <button onClick={() => setAsking(false)}>Keep them</button>
      </div>
    </div>
  );
}

function Chat(props: {
  person: Conversation;
  /** A message to show first. */
  find: string | undefined;
  snapshot: Snapshot;
  close: () => void;
  onChange: (snapshot: Snapshot) => void;
}) {
  const { person, snapshot } = props;
  const [error, setError] = useState<string>();
  const [sharing, setSharing] = useState<"place" | "file">();
  const [picked, setPicked] = useState<File>();
  const [answering, setAnswering] = useState<Message>();
  const [profile, setProfile] = useState(false);
  const log = useRef<HTMLOListElement>(null);
  const { messages, earlier, loaded } = useHistory({
    load: (limit) => api.messages(person.id, limit),
    after: snapshot,
    find: props.find,
    log,
    onError: setError,
  });
  const fresh = useFresh(messages.map((message) => `${message.outgoing}${message.id}`), loaded);
  const shown = collapseLive(messages);
  const sharingLive = useLiveShares().find((share) => share.contact === person.id);
  const stop = () => void stopLive(person.id).then(api.load).then(props.onChange, () => {});
  const link = snapshot.nearby.find(({ id }) => id === person.id);
  const still = stillMotion(snapshot.reduced_motion);
  const moment = useMoment(person.verified, Boolean(link));

  const run = (change: Promise<Snapshot>) => {
    setError(undefined);
    change.then(props.onChange, (code) => setError(errorMessage(code)));
  };

  return (
    <section className="chat" aria-label={`Conversation with ${person.username}`}>
      <header>
        <button className="back" onClick={props.close}><Icon name="back" /><span>Back</span></button>
        <button
          type="button"
          className="who"
          aria-label={`About ${person.username}`}
          aria-haspopup="dialog"
          onClick={() => setProfile(true)}
        >
          <Avatar id={person.id} name={person.username} picture={person.picture} live online={Boolean(link)} />
        </button>
        <div>
          <h2>
            <button type="button" className="who-name" aria-haspopup="dialog" onClick={() => setProfile(true)}>
              {person.username}
            </button>
          </h2>
          <p className="muted">
            <span role="status">{link?.typing && `${person.username} is typing…`}</span>
            {moment === "error" && <Motion kind="error" mini still={still} className="motion-inline" />}
            {link?.typing ? " " : link ? `Connected over ${ROUTES[link.route]} · ` : "Not connected · "}
            {!link?.typing && (person.verified ? "Verified" : "Not verified")}
          </p>
        </div>
      </header>
      {moment === "granted" && (
        <div className="moment" role="status">
          <Motion kind="granted" start={0.2} still={still} label={`${person.username} is verified`} />
        </div>
      )}
      {profile && (
        <ContactSheet
          id={person.id}
          username={person.username}
          shortCode={person.short_code}
          picture={person.picture}
          online={link && ROUTES[link.route]}
          onClose={() => setProfile(false)}
        />
      )}
      {person.name_conflict && (
        <p className="warning">
          Someone else you know uses this name too. This is <span className="mono">{person.short_code}</span>.
        </p>
      )}
      <details>
        <summary>Verify, mute, block or delete</summary>
        <p>
          Compare this number with the one on {person.username}'s screen, in person. If they match, nobody is
          pretending to be them.
        </p>
        <p className="mono number">{person.safety_number}</p>
        <div className="actions">
          <button onClick={() => run(api.setVerified(person.id, !person.verified))}>
            {person.verified ? "Remove verification" : "The numbers match"}
          </button>
          <MuteButton muted={person.muted} onChange={(muted) => run(api.setMuted(person.id, muted))} />
          {person.relationship !== "blocked" && (
            <button onClick={() => run(api.blockContact(person.id))}>Block {person.username}</button>
          )}
          {messages.length > 0 && (
            <DeleteMessages others={person.username} onDelete={() => run(api.deleteMessages(person.id))} />
          )}
        </div>
        <p className="muted">
          Muting stops notifications about {person.username}'s messages on this device. Emergency alerts still notify you.
        </p>
      </details>
      {sharingLive && (
        <p className="live-banner" role="status">
          <span className="live-dot" aria-hidden="true" />
          Sharing your live location until {new Date(sharingLive.until_ms).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" })}
          <button onClick={stop}>Stop</button>
        </p>
      )}
      <ol className="log" aria-label="Messages" tabIndex={0} ref={log}>
        {earlier && <li className="first"><button onClick={earlier}>Show earlier messages</button></li>}
        {messages.length === 0 && <li className="first muted">No messages yet. They are encrypted for {person.username} only.</li>}
        {shown.map((message, index) => (
          <Fragment key={`${message.outgoing}${message.id}`}>
            <DayLine at={message.created_at_ms} before={shown[index - 1]?.created_at_ms} />
            <li
              data-id={message.id}
              className={
                [message.outgoing && "own", message.id === props.find && "found", fresh.has(`${message.outgoing}${message.id}`) && "fresh"]
                  .filter(Boolean)
                  .join(" ") || undefined
              }
            >
              {message.file ? (
                <FileCard message={message} person={person.id} link={link} run={run} />
              ) : message.place?.live_session ? (
                <LivePlaceNote place={message.place} own={message.outgoing} onStop={stop} />
              ) : message.place ? (
                <PlaceNote place={message.place} own={message.outgoing} />
              ) : (
                <>
                {message.reply && (
                  <Quote
                    quote={message.reply}
                    person={person.username}
                    onShow={() => log.current?.querySelector(`[data-id="${message.reply!.id}"]`)?.scrollIntoView({ block: "center" })}
                  />
                )}
                <Bubble
                  className={message.alert ? "alert" : undefined}
                  copy={message.text}
                  onDelete={() => run(api.deleteMessage(person.id, message.id, message.outgoing))}
                  onReply={person.relationship === "added" && !message.alert ? () => setAnswering(message) : undefined}
                >
                  {message.alert && <strong>Emergency alert: {ALERTS[message.alert]}{message.text && "\n"}</strong>}
                  <MessageText text={message.text} still={still} />
                </Bubble>
                </>
              )}
              <span className="muted">
                {message.outgoing && !message.seen_at_ms && MOTION_OF[message.state] && (
                  <Motion kind={MOTION_OF[message.state]!} mini still={still} className="motion-inline" />
                )}
                {new Date(message.created_at_ms).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" })}
                {message.outgoing &&
                  (message.seen_at_ms
                    ? ` · Seen ${new Date(message.seen_at_ms).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit", second: "2-digit" })}`
                    : !(message.file && message.state === "delivered") && ` · ${STATES[message.state] ?? message.state}`)}
              </span>
            </li>
          </Fragment>
        ))}
      </ol>
      <p className="error" role="alert">{error}</p>
      {person.relationship === "added" ? (
        sharing === "file" ? (
          <SendFile
            to={person.username}
            id={person.id}
            initial={picked}
            onSent={() => api.load().then(props.onChange)}
            close={() => setSharing(undefined)}
          />
        ) : sharing ? (
          <SharePlace
            to={person.username}
            contact={person.id}
            onLive={() => void api.load().then(props.onChange)}
            send={(place) => api.sendPlace(person.id, place).then(api.load).then(props.onChange)}
            close={() => setSharing(undefined)}
          />
        ) : (
          <>
            <MessageForm
              send={(text) => (answering ? api.sendReply(person.id, text, answering.id) : api.sendText(person.id, text))}
              onSent={(next) => {
                setAnswering(undefined);
                props.onChange(next);
              }}
              replying={
                answering && {
                  to: answering.outgoing ? "your message" : person.username,
                  text: answering.text,
                  cancel: () => setAnswering(undefined),
                }
              }
              onError={setError}
              onTyping={(now) => void api.typing(person.id, now).catch(() => undefined)}
              onAttach={(choice) => {
                setPicked(choice.kind === "file" ? choice.file : undefined);
                setSharing(choice.kind);
              }}
              voice={(file) => sendVoice(person.id, file).then(props.onChange)}
            />
          </>
        )
      ) : (
        <div className="actions">
          <button className="main" onClick={() => run(api.addContact(person.id))}>
            {person.relationship === "blocked" ? `Unblock ${person.username}` : `Accept ${person.username}`}
          </button>
        </div>
      )}
    </section>
  );
}
