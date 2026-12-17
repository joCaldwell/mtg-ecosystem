/** The bar's words for the viewer's move: what the main button answers, and
 * the tab title's mark while the tab is hidden. Pure, so the table's
 * effects only apply them. */

/** The main button names what priority answers: the top of the stack as
 * the stack shows it ("Lightning Bolt", "Impact Tremors: trigger"), or a
 * bare Pass with an empty stack. */
export function passLabel(top: string | null | undefined): string {
  if (!top) return 'Pass';
  return `Resolve ${top.replace(/: (trigger|ability)$/, ' $1')}`;
}

/** The label in two: what a narrow bar keeps, and what it drops (a legend's
 * title, "trigger"). */
export function passParts(label: string): [string, string] {
  const cut = label.search(/, | (trigger|ability)$/);
  return cut < 0 ? [label, ''] : [label.slice(0, cut), label.slice(cut)];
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
