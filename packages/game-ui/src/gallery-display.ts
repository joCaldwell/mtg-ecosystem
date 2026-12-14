/** How the Gallery lays its cards out: the host keeps it between games. */
export interface GalleryDisplay {
  readonly view: 'grid' | 'list';
  /** Card size in the grid, 1–10: 13 − size columns. Null fits two whole rows to the Gallery's height. */
  readonly cardSize: number | null;
}

export const GALLERY_DISPLAY: GalleryDisplay = { view: 'grid', cardSize: null };
export const GALLERY_SIZES = { min: 1, max: 10 } as const;
/** Grid columns at a card size. */
export const galleryCols = (size: number) => 13 - size;

/** A stored display, or the default for anything else. */
export function galleryDisplay(stored: unknown): GalleryDisplay {
  const given = stored && typeof stored === 'object' ? stored as Partial<GalleryDisplay> : {};
  const size = Number(given.cardSize);
  return { view: given.view === 'list' ? 'list' : 'grid', cardSize: given.cardSize !== null && Number.isInteger(size) && size >= GALLERY_SIZES.min && size <= GALLERY_SIZES.max ? size : null };
}

/** The largest card size, no larger than 7 (six columns), whose first two
 * rows of `count` cards fit `height` in a grid `width` wide; `ratio` is a
 * card's height over its width. */
export function fitGallerySize(width: number, height: number, gap: number, ratio: number, count: number): number {
  for (let size = 7; size > GALLERY_SIZES.min; size--) {
    const cols = galleryCols(size), rows = Math.min(2, Math.ceil(count / cols));
    if (rows * (ratio * (width - (cols - 1) * gap) / cols + gap) - gap <= height) return size;
  }
  return GALLERY_SIZES.min;
}
