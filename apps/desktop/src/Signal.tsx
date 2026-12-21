import { Scope } from "./Astra";
import type { Nearby } from "./api";

const MAX_SHOWN = 8;

/**
 * This device in the middle and the connected ones around it. It repeats the
 * list beside it, so screen readers skip it. Places don't mean directions.
 */
export function Signal({ name, on, nearby, still = false }: { name: string; on: boolean; nearby: Nearby[]; still?: boolean }) {
  const shown = nearby.slice(0, MAX_SHOWN);
  return (
    <div className="radar">
    {/* A real sweep underneath; the drawing on top shows who is really connected. */}
    <Scope still={still} />
    <svg className={on && nearby.length === 0 ? "signal searching" : "signal"} data-on={on} viewBox="0 0 320 320" aria-hidden="true">
      <circle className="ring" cx="160" cy="160" r="150" />
      <circle className="ring" cx="160" cy="160" r="105" />
      <circle className="ring" cx="160" cy="160" r="60" />
      <path className="sweep" d="M160 160 160 10A150 150 0 0 1 266 54z" />
      <circle className="wave" cx="160" cy="160" r="150" />
      {shown.map((person, index) => {
        const angle = -Math.PI / 5 + (index / shown.length) * Math.PI * 2;
        const x = 160 + Math.cos(angle) * 105;
        const y = 160 + Math.sin(angle) * 105;
        return (
          <g key={person.id} className={`peer ${person.route}`}>
            <line x1="160" y1="160" x2={x} y2={y} />
            <circle cx={x} cy={y} r="22" />
            <text x={x} y={y}>{person.username.charAt(0).toUpperCase()}</text>
          </g>
        );
      })}
      <circle className="self" cx="160" cy="160" r="30" />
      <text className="self-name" x="160" y="160">{name.charAt(0).toUpperCase()}</text>
    </svg>
    </div>
  );
}
