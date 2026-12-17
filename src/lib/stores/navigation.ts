import { writable, get } from "svelte/store";
import { detailGallery } from "./detail";

export type NavPage =
  | "home"
  | "search"
  | "popular"
  | "favorites"
  | "watched"
  | "history"
  | "downloads"
  | "settings";

export const currentPage = writable<NavPage>("home");
export const sidebarCollapsed = writable<boolean>(false);

/** Pages visited through navigateTo, oldest first (for the Back button / gesture). */
const pageHistory: NavPage[] = [];
const HISTORY_MAX = 30;

/**
 * Navigate from a nav control (sidebar, bottom tab bar, top bar).
 *
 * Also closes the online gallery detail. When the detail is expanded to full
 * page it hides the page content, so without this a nav click changed the page
 * underneath but the user kept seeing the detail — the click looked dead.
 */
export function navigateTo(page: NavPage) {
  if (get(detailGallery) !== null) detailGallery.set(null);
  const from = get(currentPage);
  if (from !== page) {
    pageHistory.push(from);
    if (pageHistory.length > HISTORY_MAX) pageHistory.shift();
  }
  currentPage.set(page);
}

/** Go back to the previous page. Returns false when there is nowhere to go. */
export function navigateBack(): boolean {
  const prev = pageHistory.pop();
  if (prev === undefined) return false;
  if (get(detailGallery) !== null) detailGallery.set(null);
  currentPage.set(prev);
  return true;
}
