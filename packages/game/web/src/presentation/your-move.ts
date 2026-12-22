/** The bar's words for the viewer's move: what the main button answers, and
 * the tab title's mark while the tab is hidden. Pure, so the table's
 * effects only apply them. */

/** The main button names what priority answers: the top of the stack as
 * the stack shows it ("Lightning Bolt", "Impact Tremors: trigger"; `copy`,
 * a copy of it), or a bare Pass with an empty stack. */
export function passLabel(top: string | null | undefined, copy = false): string {
  if (!top) return 'Pass';
  return `Resolve ${top.replace(/: (trigger|ability)$/, ' $1')}${copy ? ' copy' : ''}`;
}

/** The label in three: its name, then what a narrow bar drops, a legend's
 * title and (only short of room) its kind. */
export function passParts(label: string): { name: string; title: string; kind: string } {
  const [, name = label, title = '', kind = ''] = /^(.*?)(, .*?)?((?: trigger| ability| emblem)?(?: copy)?)$/.exec(label) ?? [];
  return { name, title, kind };
}

const MARK = '● Your move · ';
/** The title with the your-move mark, added once. */
export function markTitle(title: string): string {
  return title.startsWith(MARK) ? title : `${MARK}${title}`;
}
/** The title the mark was added to. */
export function unmarkTitle(title: string): string {
  return title.startsWith(MARK) ? title.slice(MARK.length) : title;
}
/** The title to show: marked while the viewer has a move and the tab is hidden. */
export function moveTitle(title: string, move: boolean, hidden: boolean): string {
  return move && hidden ? markTitle(title) : unmarkTitle(title);
}
