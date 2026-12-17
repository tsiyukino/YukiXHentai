import { writable } from "svelte/store";
import type { Gallery } from "$lib/api/galleries";

/** Gallery shown in the detail slide-in panel (null = closed). */
export const detailGallery = writable<Gallery | null>(null);

/** True when the detail was opened from the local library page.
 *  Controls whether GalleryDetail goes fully offline (no network calls).
 *  False for all other openers (home, search, favorites, history). */
export const detailOpenedAsLocal = writable<boolean>(false);

// Page entries, thumbnails and images of the open gallery live in the shared
// gallery session: see stores/gallerySession.svelte.ts.
