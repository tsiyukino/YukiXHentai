/**
 * Row sizing shared by every virtualized gallery view.
 *
 * VirtualGrid / VirtualList position rows with pure math, so these numbers
 * MUST match the rendered height of GalleryCard / GalleryListItem exactly.
 * If they drift, rows overlap or leave gaps and the list "jumps" while scrolling.
 */

/** GalleryListItem: 70px thumb + 2 × 0.65rem padding + 2px border ≈ 92.8px. */
export const LIST_ROW_HEIGHT = 93;

/**
 * GalleryCard height for a given (stretched) column width:
 * 3:4 thumbnail inside a 1px border + fixed 8.5rem (136px) info block + 2px border.
 */
export function cardRowHeight(columnWidth: number): number {
  return ((columnWidth - 2) * 4) / 3 + 138;
}

/** Compact (phone) GalleryCard: same thumbnail, 84px info block, 2px border. */
export function cardRowHeightCompact(columnWidth: number): number {
  return ((columnWidth - 2) * 4) / 3 + 86;
}
