import type { SVGAttributes } from "react";

// Simple 16x16 stroke icons. The first six are the prototype's; the rest follow
// the same weight.
const folder = "M1.5 4a1 1 0 011-1H6l1.5 2h6a1 1 0 011 1v6a1 1 0 01-1 1h-11a1 1 0 01-1-1z";
const PATHS = {
  lock: "M4 7h8q1 0 1 1v5q0 1-1 1H4q-1 0-1-1V8q0-1 1-1M5 7V5a3 3 0 0 1 6 0v2M8 10v1",
  unlock: "M4 7h8q1 0 1 1v5q0 1-1 1H4q-1 0-1-1V8q0-1 1-1M10 7V4a2.5 2.5 0 0 1 5 0M8 10v1",
  shuffle: "M1.5 4H3c4 0 5 8 9 8h2m-2-2 2 2-2 2M1.5 12H3c1.3 0 2.3-.8 3.4-2.1M9.4 6.1C10.4 4.8 11 4 12 4h2m-2-2 2 2-2 2",
  dice: "M4 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2M5 5h.2M11 5h.2M8 8h.2M5 11h.2M11 11h.2",
  bot: "M2 5h12v9H2zM8 5V2M6.5 2h3M5.5 8v3M10.5 8v3",
  folder,
  group: "M2 2.5h9 M5 5.5h9 M2 10h9 M5 13h9",
  folderPlus: folder + " M8 7v4 M6 9h4",
  grid: "M2 2h5v5H2zM9 2h5v5H9zM2 9h5v5H2zM9 9h5v5H9z",
  home: "M2 7l6-5 6 5 M3.5 6.5V14h9V6.5 M6.5 14V9h3v5",
  play: "M5 2.5L13 8l-8 5.5z",
  inbox: "M2 9l2-6h8l2 6v4H2z M2 9h3l1 2h4l1-2h3",
  decks: "M3 5h10v8H3z M5 2.5h6",
  memories: "M4 2h8v12l-4-3-4 3z",
  activity: "M1 8h3l2-5 3 10 2-5h4",
  profile: "M8 8a3 3 0 100-6 3 3 0 000 6z M2.5 14c.6-3 2.8-4 5.5-4s4.9 1 5.5 4",
  people: "M6 7.5a2.5 2.5 0 100-5 2.5 2.5 0 000 5z M1.5 13.5c.5-2.5 2.2-3.5 4.5-3.5s4 1 4.5 3.5 M11 7.5a2 2 0 100-4 M12.5 10c1.2.4 1.9 1.6 2 3.5",
  settings: "M2 5h7 M12 5h2 M2 11h2 M7 11h7 M10.5 3.5v3 M5.5 9.5v3",
  signOut: "M7 2H2v12h5 M6 8h8 M11 5l3 3-3 3",
  back: "M13 8H3 M7 4L3 8l4 4",
  // The left rail itself: a panel with its divider, the chevron says which way it moves.
  sidebarCollapse: "M3 2.5h10a1 1 0 011 1v9a1 1 0 01-1 1H3a1 1 0 01-1-1v-9a1 1 0 011-1z M6 2.5v11 M11 6L9 8l2 2",
  sidebarExpand: "M3 2.5h10a1 1 0 011 1v9a1 1 0 01-1 1H3a1 1 0 01-1-1v-9a1 1 0 011-1z M6 2.5v11 M9 6l2 2-2 2",
  pencil: "M2 14l3.5-.8L14 4.7 11.3 2 2.8 10.5z M9.5 3.8l2.7 2.7",
  close: "M4 4l8 8 M12 4l-8 8",
  skip: "M4 4l4 4-4 4M12 3v10",
  check: "M3 8.5l3.2 3.2L13 4.8",
  plus: "M8 3v10 M3 8h10",
  minus: "M3 8h10",
  // A list of entries: the game log.
  log: "M2.5 4h.01 M5.5 4h8 M2.5 8h.01 M5.5 8h8 M2.5 12h.01 M5.5 12h5",
  chevronDown: "M4 6l4 4 4-4",
  // A step, not a dropdown: the shaft keeps these from reading as a chevron.
  arrowUp: "M8 13V3 M4 7l4-4 4 4",
  arrowDown: "M8 3v10 M4 9l4 4 4-4",
  undo: "M5.5 3.5l-3 3 3 3 M2.5 6.5H9a4 4 0 010 8H6",
  redo: "M10.5 3.5l3 3-3 3 M13.5 6.5H7a4 4 0 000 8h3",
  search: "M7 12a5 5 0 100-10 5 5 0 000 10z M11 11l3 3",
  // Three dots: zero-length segments with round caps, drawn thicker so they read.
  more: "M3.5 8h.01 M8 8h.01 M12.5 8h.01",
  // Sharing (contract §18): private is the outbox, public the globe, unlisted the link.
  share: "M8 10V2 M5 5l3-3 3 3 M3.5 8v5.5h9V8",
  globe: "M8 14.5a6.5 6.5 0 100-13 6.5 6.5 0 000 13z M1.5 8h13 M8 1.5c1.8 1.8 2.6 4 2.6 6.5S9.8 12.7 8 14.5 M8 1.5C6.2 3.3 5.4 5.5 5.4 8s.8 4.7 2.6 6.5",
  link: "M6.6 9.4a2.6 2.6 0 003.7 0l2.3-2.3a2.6 2.6 0 10-3.7-3.7l-.9.9 M9.4 6.6a2.6 2.6 0 00-3.7 0L3.4 8.9a2.6 2.6 0 103.7 3.7l.9-.9",
  // Delete: a lid with its handle, and a tapered bin with two ribs.
  trash: "M2.5 4.5h11 M6.5 4.5V2.8h3v1.7 M4 4.5l.7 8.7h6.6l.7-8.7 M6.7 7v3.8 M9.3 7v3.8",
  // Deck lifecycle.
  paper: "M2.5 4v8.5h1 M5.5 2.5h8v11h-8z",
  theorycrafted: "M5.5 2h5 M6.5 2v4l-4 6.5q-.8 1.5 1 1.5h9q1.8 0 1-1.5L9.5 6V2 M4.5 9.5h7",
  archived: "M2 2.5h12v3H2z M3 5.5v8h10v-8 M6.5 8h3",
  // Deck actions in the More menu.
  fork: "M4.5 1.5v13 M11.5 1.5V5c0 3-7 3-7 6",
  compare: "M2.5 5.5h10 M10 3l2.5 2.5L10 8 M13.5 10.5h-10 M6 8l-2.5 2.5L6 13",
  import: "M8 2v8 M5 7l3 3 3-3 M3.5 9v4.5h9V9",
  export: "M4 1.5h5.5l3 3v10H4z M9.5 1.5v3h3 M6 8h4 M6 11h4",
  tag: "M2 2h5.6L14 8.4 8.4 14 2 7.6z M5 5h.01",
  // A limit or gap the reader should know about; drawn beside amber words, never alone.
  warning: "M8 2L14.5 13.5h-13z M8 6.5v3 M8 11.6h.01",
  // Something failed: drawn red beside plain words (ErrorLine, ErrorPanel, an error toast).
  alert: "M8 14.2a6.2 6.2 0 100-12.4 6.2 6.2 0 000 12.4z M8 4.8v3.6 M8 11h.01",
  retry: "M13 8a5 5 0 11-1.5-3.6 M13 2.5v3h-3",
} as const;

export type IconName = keyof typeof PATHS;

export interface IconProps extends Omit<SVGAttributes<SVGSVGElement>, "name"> {
  name: IconName;
  size?: number;
}

export function Icon({ name, size = 14, ...rest }: IconProps) {
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 16 16"
      fill="none"
      stroke="currentColor"
      strokeWidth={name === "more" ? 2.4 : 1.4}
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden="true"
      focusable="false"
      {...rest}
    >
      <path d={PATHS[name]} />
    </svg>
  );
}
