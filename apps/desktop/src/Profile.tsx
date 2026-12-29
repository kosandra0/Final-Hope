import { type ReactNode, useEffect, useRef, useState } from "react";
import { Avatar } from "./Avatar";
import { ROUTES } from "./routes";
import { api, errorMessage, type ContactInfo, type Group, type GroupMember, type Snapshot } from "./api";

const DAY = { day: "numeric", month: "short", year: "numeric" } as const;
const TIME = { hour: "2-digit", minute: "2-digit" } as const;

/** "Today at 14:02", "Yesterday at …" or a date. */
export function when(ms: number, now = Date.now()): string {
  const at = new Date(ms);
  const days = Math.round((new Date(now).setHours(0, 0, 0, 0) - new Date(ms).setHours(0, 0, 0, 0)) / 86_400_000);
  const time = at.toLocaleTimeString([], TIME);
  if (days === 0) return `Today at ${time}`;
  if (days === 1) return `Yesterday at ${time}`;
  return `${at.toLocaleDateString([], DAY)} at ${time}`;
}

/** A panel over the app. Esc, Close or a tap outside closes it, and focus goes back. */
/** `keep`: a click on the backdrop leaves it open (for a dialog that opens under a finger). */
export function Sheet(props: { title: string; onClose: () => void; children: ReactNode; className?: string; keep?: boolean }) {
  const heading = useRef<HTMLHeadingElement>(null);
  const close = useRef(props.onClose);
  close.current = props.onClose;
  useEffect(() => {
    const before = document.activeElement as HTMLElement | null;
    heading.current?.focus();
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        event.stopPropagation();
        close.current();
      }
    };
    addEventListener("keydown", onKey);
    return () => {
      removeEventListener("keydown", onKey);
      before?.focus?.();
    };
  }, []);
  return (
    <div className="sheet-layer" onClick={(event) => !props.keep && event.target === event.currentTarget && props.onClose()}>
      <section className={`sheet ${props.className ?? ""}`} role="dialog" aria-modal="true" aria-label={props.title}>
        <header>
          <h2 ref={heading} tabIndex={-1} data-text={props.title}>{props.title}</h2>
          <button type="button" onClick={props.onClose}>Close</button>
        </header>
        {props.children}
      </section>
    </div>
  );
}

function Stat(props: { label: string; value: number | string }) {
  return (
    <div className="stat">
      <dt>{props.label}</dt>
      <dd>{props.value}</dd>
    </div>
  );
}

/** Who someone is, and what this device knows about the two of you. */
export function ContactSheet(props: {
  id: string;
  username: string;
  shortCode: string;
  picture: number;
  /** Linked now, and how. */
  online?: string;
  /** Shown above the counts, for a member seen from a group. */
  note?: string;
  onClose: () => void;
}) {
  const [info, setInfo] = useState<ContactInfo>();
  const [error, setError] = useState<string>();
  useEffect(() => {
    api.contactInfo(props.id).then(setInfo, (code) => setError(errorMessage(code)));
  }, [props.id]);

  const seen = props.online
    ? `Connected now over ${props.online}`
    : !info
      ? "…"
      : info.last_seen_hidden
        ? "Hidden"
        : info.last_seen_ms
          ? when(info.last_seen_ms)
          : "Not connected yet";

  return (
    <Sheet title={props.username} onClose={props.onClose} className="profile">
      <div className="profile-head">
        <Avatar id={props.id} name={props.username} picture={props.picture} live large online={Boolean(props.online)} />
        <div>
          <p className="mono profile-code" aria-label={`Short code ${props.shortCode}`}>{props.shortCode}</p>
          <p className={props.online ? "profile-online" : "muted"}>{props.online ? seen : `Last seen: ${seen}`}</p>
        </div>
      </div>
      {props.note && <p className="muted">{props.note}</p>}
      <p className="error" role="alert">{error}</p>
      {info && (
        <>
          <dl className="stats">
            <Stat label="Messages sent" value={info.sent} />
            <Stat label="Messages received" value={info.received} />
            <Stat label="Files sent" value={info.files_sent} />
            <Stat label="Files received" value={info.files_received} />
            <Stat label="Voice notes sent" value={info.voice_sent} />
            <Stat label="Voice notes received" value={info.voice_received} />
          </dl>
          <p className="muted">
            First met {when(info.first_met_ms)}. Counts are of what is on this device; deleted messages are not counted.
          </p>
        </>
      )}
    </Sheet>
  );
}

/** A group's members. Contacts among them can be opened. */
export function GroupSheet(props: { group: Group; snapshot: Snapshot; onClose: () => void }) {
  const { group, snapshot } = props;
  const [member, setMember] = useState<GroupMember>();
  const joined = group.members.filter(({ joined }) => joined).length;
  const invited = group.members.length - joined;

  if (member) {
    const link = snapshot.nearby.find(({ id }) => id === member.id);
    const note = `${member.owner ? "Made this group" : member.joined ? "In this group" : "Invited, not joined yet"}.`;
    if (member.contact) {
      return (
        <ContactSheet
          id={member.id}
          username={member.username}
          shortCode={member.short_code}
          picture={member.picture}
          online={link ? ROUTES[link.route] : undefined}
          note={note}
          onClose={() => setMember(undefined)}
        />
      );
    }
    return (
      <Sheet title={member.username} onClose={() => setMember(undefined)} className="profile">
        <div className="profile-head">
          <Avatar id={member.id} name={member.username} picture={member.picture} large />
          <div>
            <p className="mono profile-code">{member.short_code}</p>
            <p className="muted">{member.ourselves ? "You" : note}</p>
          </div>
        </div>
        {!member.ourselves && (
          <p className="muted">
            {member.username} is not one of your contacts, so this device knows only their name and code. Last seen and
            counts are shown for contacts.
          </p>
        )}
      </Sheet>
    );
  }

  return (
    <Sheet title={group.name} onClose={props.onClose} className="profile">
      <dl className="stats">
        <Stat label="Members" value={joined} />
        <Stat label="Invited" value={invited} />
      </dl>
      {group.owner && <p className="muted">Made by {group.owned ? "you" : group.owner}.</p>}
      <ul className="members" aria-label="Members">
        {group.members.map((one) => {
          const linked = snapshot.nearby.some(({ id }) => id === one.id);
          return (
            <li key={one.id}>
              <button type="button" onClick={() => setMember(one)}>
                <Avatar id={one.id} name={one.username} picture={one.picture} online={!one.ourselves && linked} />
                <span className="wide">
                  <b>{one.ourselves ? `${one.username} (you)` : one.username}</b>
                  <span className="muted">
                    {one.owner ? "Owner" : one.joined ? "Member" : "Invited"}
                    {linked && " · connected"}
                  </span>
                </span>
                <span className="mono muted">{one.short_code}</span>
              </button>
            </li>
          );
        })}
      </ul>
    </Sheet>
  );
}
