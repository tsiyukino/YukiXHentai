import { writable } from "svelte/store";
import type { Gallery } from "$lib/api/galleries";

/** Gallery currently open in the local detail panel (null = closed).
 *  Local galleries open in the shared reader (stores/reader.ts, readerLocal = true). */
export const localDetailGallery = writable<Gallery | null>(null);
