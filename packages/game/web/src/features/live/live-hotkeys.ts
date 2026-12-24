export const LIVE_HOTKEYS = [
  { title: 'Turn', keys: [['Space', 'Pass priority, or the highlighted choice'], ['A', 'Accept, when a card says you may'], ['Hold Ctrl', 'Full control: stop at every priority']] },
  { title: 'Payment', keys: [['W U B R G C', 'Choose mana'], ['Ctrl+Z', 'Undo the last pick'], ['Esc', 'Take back the last pick']] },
  { title: 'Stack', keys: [['S', 'Focus the stack'], ['↑ ↓', 'Walk the stack, or move a trigger being ordered'], ['Enter', "The object's choices"]] },
  { title: 'Table', keys: [['V', 'Switch between focused and panoramic views'], ['0', 'Show your board'], ['1–5', "Show that seat's board"], ['Shift', 'Show the other face'], ['Esc', "Close a menu or viewer, or skip the bots' turns"]] },
  { title: 'Cards', keys: [['Click', 'Choose what core offers'], ['Right-click', "The card's choices"], ['Drag', 'Attack a seat, block an attacker, play from hand'], ['Esc', 'Take back the last pick']] },
  { title: 'Help', keys: [['?', 'This list']] },
] as const;

export const REPLAY_HOTKEYS = [
  { title: 'Replay', keys: [
    ['Space', 'Play or pause'],
    ['← →', 'Previous or next action, or decision when Decisions is on'],
    ['Shift+← →', 'Step one action while Decisions is on'],
    ['D', 'Step through your decisions'],
  ] },
  LIVE_HOTKEYS[3], LIVE_HOTKEYS[5],
] as const;
