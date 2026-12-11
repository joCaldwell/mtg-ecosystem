export const LIVE_HOTKEYS = [
  { title: 'Turn', keys: [['Space', 'Pass priority, or the highlighted choice'], ['Hold Ctrl', 'Full control: stop at every priority']] },
  { title: 'Table', keys: [['0', 'Show your board'], ['1–5', "Show that seat's board"], ['Shift', 'Show the other face'], ['Esc', 'Close a menu or viewer']] },
  { title: 'Cards', keys: [['Click', 'Choose what core offers'], ['Right-click', "The card's choices"], ['Drag', 'Attack a seat, block an attacker, play from hand']] },
  { title: 'Help', keys: [['?', 'This list']] },
] as const;
