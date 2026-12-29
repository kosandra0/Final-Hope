/** How many colour pairs `styles.css` has. */
const COLOURS = 6;

/** The animated pictures that come with the app, by number (1 to 10). */
export const PICTURES = [
  "Root Phantom",
  "Dead Signal",
  "Oni Protocol",
  "Neon Veil",
  "Poltergeist",
  "Cipher Eye",
  "Void Walker",
  "Hex Wolf",
  "Red Shift",
  "Spectre",
] as const;

const still = () =>
  document.documentElement.dataset.reducedMotion === "true" || matchMedia("(prefers-reduced-motion: reduce)").matches;

/**
 * A person's chosen animated picture, or else the first letter of their name in a colour that comes
 * from their key. Two people with the same name usually get different colours, but neither is proof
 * of who someone is: that is what the safety number is for. `live` plays the loop; lists show its
 * still frame, so a long list does not play many videos at once on a phone.
 */
export function Avatar(props: { id: string; name: string; picture?: number; live?: boolean; large?: boolean; online?: boolean }) {
  const face = <Face {...props} />;
  if (props.online === undefined) return face;
  // A dot on the picture while their device is connected to this one, as in other messengers.
  return (
    <span className="presence" data-online={props.online || undefined}>
      {face}
      {props.online && <span className="online-dot" aria-hidden="true" />}
    </span>
  );
}

function Face({ id, name, picture = 0, live = false, large = false }: { id: string; name: string; picture?: number; live?: boolean; large?: boolean }) {
  if (picture >= 1 && picture <= PICTURES.length) return <Picture picture={picture} live={live} large={large} />;
  let sum = 0;
  for (const letter of id) sum = (sum * 31 + letter.charCodeAt(0)) % 9973;
  return (
    <span className="avatar" data-colour={sum % COLOURS} data-letter={name.charAt(0).toUpperCase()} aria-hidden="true" />
  );
}

/** Words for screen readers next to a name, since the dot itself is only a picture. */
export function OnlineText({ online }: { online: boolean }) {
  return online ? <span className="hidden-text">, online</span> : null;
}

export function Picture({ picture, live, large = false }: { picture: number; live: boolean; large?: boolean }) {
  const poster = `/avatars/${picture}.jpg`;
  return (
    <span className={large ? "avatar picture large" : "avatar picture"} aria-hidden="true">
      {live && !still() ? (
        <video src={`/avatars/${picture}.mp4`} poster={poster} autoPlay muted loop playsInline disablePictureInPicture />
      ) : (
        <img src={poster} alt="" />
      )}
    </span>
  );
}
