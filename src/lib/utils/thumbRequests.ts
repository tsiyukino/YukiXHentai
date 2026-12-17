import { downloadThumbnailsForGids, type Gallery } from "$lib/api/galleries";

/**
 * Viewport-driven cover thumbnail requests, shared by Home, Search and
 * Favorites (each used to carry its own copy of this logic, and Search's copy
 * never retried a thumbnail that failed).
 *
 * - Visible galleries without a thumbnail are collected and sent in one
 *   `download_thumbnails_for_gids` call, debounced while scrolling.
 * - A gid is requested once. If it still has no thumbnail after
 *   `retryAfterMs` (backend timeout / transient failure) it becomes
 *   requestable again and `onRetryWindow` fires so the view can re-check.
 */
export function createThumbRequester(opts: {
  /** Current thumbnail state for a gid (true = has a local thumbnail). */
  hasThumb: (gid: number) => boolean;
  onRetryWindow?: () => void;
  debounceMs?: number;
  retryAfterMs?: number;
}) {
  const debounceMs = opts.debounceMs ?? 150;
  const retryAfterMs = opts.retryAfterMs ?? 20_000;
  const pending = new Set<number>();
  const requested = new Set<number>();
  const timers = new Set<ReturnType<typeof setTimeout>>();
  let debounce: ReturnType<typeof setTimeout> | null = null;

  function flush() {
    debounce = null;
    const gids = [...pending];
    pending.clear();
    if (gids.length === 0) return;
    for (const gid of gids) requested.add(gid);
    downloadThumbnailsForGids(gids).catch((err) => {
      console.warn("[thumbs] download request failed:", err);
      for (const gid of gids) requested.delete(gid);
    });
    const retry = setTimeout(() => {
      timers.delete(retry);
      for (const gid of gids) if (!opts.hasThumb(gid)) requested.delete(gid);
      opts.onRetryWindow?.();
    }, retryAfterMs);
    timers.add(retry);
  }

  /** Ask for thumbnails of these gids (already-requested ones are skipped). */
  function want(gids: Iterable<number>) {
    let added = false;
    for (const gid of gids) {
      if (requested.has(gid) || pending.has(gid)) continue;
      pending.add(gid);
      added = true;
    }
    if (!added) return;
    if (debounce) clearTimeout(debounce);
    debounce = setTimeout(flush, debounceMs);
  }

  /** Request thumbnails for list[start, end) that don't have one yet. */
  function requestRange(list: Gallery[], start: number, end: number) {
    const gids: number[] = [];
    for (let i = Math.max(0, start); i < end && i < list.length; i++) {
      const g = list[i];
      if (!g.thumb_path && g.thumb_url) gids.push(g.gid);
    }
    want(gids);
  }

  /** Forget everything (new list loaded). */
  function reset() {
    pending.clear();
    requested.clear();
    if (debounce) clearTimeout(debounce);
    debounce = null;
  }

  function dispose() {
    reset();
    for (const t of timers) clearTimeout(t);
    timers.clear();
  }

  return { want, requestRange, reset, dispose, isRequested: (gid: number) => requested.has(gid) };
}
