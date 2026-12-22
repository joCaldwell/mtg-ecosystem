export const PLAYTEST_HOTKEYS = [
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
    ["Drag onto a card", "Attach an Aura or Equipment"], ["Right click", "Card or library menu"],
  ] },
  { title: "Looking at the top cards", keys: [
    ["T / B", "To the top or bottom"], ["H / G / E", "To hand, graveyard or exile"], ["← / →", "Earlier or later"],
    ["Esc", "Close without changes"],
  ] },
] as const;
