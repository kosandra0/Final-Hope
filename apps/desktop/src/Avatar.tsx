/** How many colour pairs `styles.css` has. */
const COLOURS = 6;

/**
 * The first letter of a name, in a colour that comes from the person's key.
 * Two people with the same name usually get different colours, but this is no
 * proof of who someone is. That is what the safety number is for.
 */
export function Avatar({ id, name }: { id: string; name: string }) {
  let sum = 0;
  for (const letter of id) sum = (sum * 31 + letter.charCodeAt(0)) % 9973;
  return (
    <span className="avatar" data-colour={sum % COLOURS} data-letter={name.charAt(0).toUpperCase()} aria-hidden="true" />
  );
}
