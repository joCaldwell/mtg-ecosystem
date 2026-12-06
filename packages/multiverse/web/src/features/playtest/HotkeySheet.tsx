import { Dialog, Kbd } from "../../ui/index.ts";
import styles from "./PlaytestTable.module.css";

const GROUPS: { title: string; keys: [string, string][] }[] = [
  { title: "Hovered card, or the selection", keys: [
    ["T", "Tap or untap"], ["F", "Turn to the other face"], ["Shift F", "Turn face down or up"], ["+ / −", "+1/+1 counter, or loyalty"],
    ["H", "To hand"], ["B", "To battlefield"], ["G", "To graveyard"], ["E", "To exile"], ["C", "To command zone"],
    ["L", "To library top"], ["Shift L", "To library bottom"], ["X", "Create a token copy"],
  ] },
  { title: "Table", keys: [
    ["D", "Draw"], ["Shift D", "Draw several"], ["M", "Mill"], ["Shift M", "Mill several"],
    ["S", "Look at the top N cards"], ["Space", "Next step of the turn"], ["Shift Space", "Previous step"], ["N", "Next turn"], ["U", "Untap all"], ["Ctrl S", "Shuffle library"],
    ["Z", "Undo"], ["Shift Z", "Redo"], ["R", "Open the roll tray"], ["Shift N", "New game"], ["Shift", "Hold to see the other face"],
    ["Esc", "Close the viewer or clear the selection"], ["?", "This list"],
  ] },
  { title: "Roll tray", keys: [
    ["D", "Dice"], ["N", "Number"], ["C", "Coin"], ["R", "Roll or flip"],
  ] },
  { title: "Mouse", keys: [
    ["Click", "Tap or untap (setting)"], ["Double-click", "Play or cast from hand; resolve from the stack"],
    ["Ctrl click", "Add to selection"], ["Drag", "Move, or box-select on the battlefield"],
    ["Right click", "Card or library menu"],
  ] },
  { title: "Looking at the top cards", keys: [
    ["T / B", "To the top or bottom"], ["H / G / E", "To hand, graveyard or exile"], ["← / →", "Earlier or later"],
    ["Esc", "Close without changes"],
  ] },
];

export function HotkeySheet({ onClose }: { onClose: () => void }) {
  return (
    <Dialog title="Keyboard shortcuts" width="lg" onClose={onClose}>
      <div className={styles.sheet}>
        {GROUPS.map(({ title, keys }) => (
          <section key={title}>
            <h3>{title}</h3>
            <dl>
              {keys.map(([key, label]) => <div key={key}><dt><Kbd>{key}</Kbd></dt><dd>{label}</dd></div>)}
            </dl>
          </section>
        ))}
      </div>
    </Dialog>
  );
}
