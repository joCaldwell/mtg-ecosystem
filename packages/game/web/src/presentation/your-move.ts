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
