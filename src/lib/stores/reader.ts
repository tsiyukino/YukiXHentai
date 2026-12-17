import { writable, type Writable } from "svelte/store";
import type { GalleryPages } from "$lib/api/reader";
import type { Gallery } from "$lib/api/galleries";

/** Currently open gallery in the reader (null = reader closed).
 *  Only gid/token/title/total_pages/showkey are used; page data comes from
 *  the shared gallery session (stores/gallerySession.svelte.ts). */
export const readerGallery = writable<GalleryPages | null>(null);

/** Current 0-based page index in the reader. */
export const readerPage = writable<number>(0);

/** Reader mode: "page" or "scroll". Remembered between launches. */
export const readerMode = persisted<"page" | "scroll">("yx-reader-mode", "page", ["page", "scroll"]);

/** Page-turn direction in page mode. "rtl" is manga order (left = next). */
export const readerDirection = persisted<"ltr" | "rtl">("yx-reader-dir", "ltr", ["ltr", "rtl"]);

/** How a page fits the screen in page mode: whole page, or full width (scroll down the page). */
export const readerFit = persisted<"contain" | "width">("yx-reader-fit", "contain", ["contain", "width"]);

/** Reading session ID (from start_reading_session). */
export const readerSessionId = writable<number | null>(null);

/** The Gallery (detail store type) that was open when the reader was launched.
 *  Used to navigate back to the detail page when closing the reader. */
export const readerSourceGallery = writable<Gallery | null>(null);

/** A writable store mirrored to localStorage (UI preference only). */
function persisted<T extends string>(key: string, fallback: T, allowed: readonly T[]): Writable<T> {
  let initial = fallback;
  try {
    const v = localStorage.getItem(key) as T | null;
    if (v && allowed.includes(v)) initial = v;
  } catch { /* no storage */ }
  const store = writable<T>(initial);
  store.subscribe((v) => {
    try { localStorage.setItem(key, v); } catch { /* ignore */ }
  });
  return store;
}
