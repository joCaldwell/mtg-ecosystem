/** How the Gallery lays its cards out: the host keeps it between games. */
export interface GalleryDisplay {
  readonly view: 'grid' | 'list';
  /** Card size in the grid, 3–8: 11 − size columns. */
  readonly size: number;
}

export const GALLERY_DISPLAY: GalleryDisplay = { view: 'grid', size: 5 };

/** A stored display, or the default for anything else. */
export function galleryDisplay(stored: unknown): GalleryDisplay {
  const given = stored && typeof stored === 'object' ? stored as Partial<GalleryDisplay> : {};
  const size = Number(given.size);
  return { view: given.view === 'list' ? 'list' : 'grid', size: Number.isInteger(size) && size >= 3 && size <= 8 ? size : GALLERY_DISPLAY.size };
}
