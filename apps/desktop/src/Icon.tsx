/** Simple line drawings on a 24 by 24 grid. They never carry meaning alone: text is always beside them. */
const SHAPES = {
  Dashboard: "M12 13v7M8.5 20h7M8.8 9.8a4.5 4.5 0 0 1 6.4 0M5.6 6.6a9 9 0 0 1 12.8 0M12 13h.01",
  Messages: "M4 5h16v11H10l-5 4v-4H4z",
  Emergency: "M12 4 2.8 20h18.4zM12 10v4.5M12 17.2h.01",
  Console: "M4 6l6 6-6 6M12 18h8",
  Settings: "M4 7h9M17 7h3M4 17h3M11 17h9M13 7a2 2 0 1 0 4 0 2 2 0 1 0-4 0M7 17a2 2 0 1 0 4 0 2 2 0 1 0-4 0",
  wifi: "M12 19h.01M8.5 15.2a5 5 0 0 1 7 0M5.3 11.7a9.6 9.6 0 0 1 13.4 0M2.2 8.2a14 14 0 0 1 19.6 0",
  bluetooth: "M7 7.5l10 9-5 4.5V3l5 4.5-10 9",
  internet: "M3 12a9 9 0 1 0 18 0 9 9 0 1 0-18 0M3 12h18M12 3c3.2 3 3.2 15 0 18M12 3c-3.2 3-3.2 15 0 18",
  back: "M14.5 5 7.5 12l7 7",
  send: "M4 12 20 4.5 15 20l-3.5-6.5zM11.5 13.5 20 4.5",
  file: "M18 11.5l-6.8 6.8a4 4 0 0 1-5.7-5.7L13 5.2a2.7 2.7 0 0 1 3.8 3.8l-7.3 7.2a1.3 1.3 0 0 1-1.9-1.8L14 8",
  place: "M12 21s-6.5-6-6.5-11a6.5 6.5 0 0 1 13 0c0 5-6.5 11-6.5 11zM9.8 10a2.2 2.2 0 1 0 4.4 0 2.2 2.2 0 1 0-4.4 0",
  group: "M6 8.5a3 3 0 1 0 6 0 3 3 0 1 0-6 0M3 19a6 6 0 0 1 12 0M15 5.8a3 3 0 0 1 0 5.4M17.5 13.8A6 6 0 0 1 21 19",
  voice: "M9 6.5a3 3 0 0 1 6 0v5a3 3 0 0 1-6 0zM5.5 11.5a6.5 6.5 0 0 0 13 0M12 18v3",
  muted: "M6 16.5V11a6 6 0 0 1 9.6-4.8M18 10.5v6H8.5M10 19.5a2.2 2.2 0 0 0 4 0M4 4l16 16",
  add: "M12 5v14M5 12h14",
  close: "M6 6l12 12M18 6 6 18",
  picture: "M4 5h16v14H4zM4 16l4.5-4.5 3.5 3.5 2.5-2.5L20 18M14.5 9.5a1.5 1.5 0 1 0 3 0 1.5 1.5 0 1 0-3 0",
  document: "M6 3h8l4 4v14H6zM14 3v4h4M9 12h6M9 15.5h6M9 19h4",
} as const;

export type IconName = keyof typeof SHAPES;

export function Icon({ name }: { name: IconName }) {
  return (
    <svg className="icon" viewBox="0 0 24 24" aria-hidden="true">
      <path d={SHAPES[name]} />
    </svg>
  );
}
