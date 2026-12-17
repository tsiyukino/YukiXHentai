import { writable } from "svelte/store";

export interface ConfirmRequest {
  title: string;
  message?: string;
  confirmLabel?: string;
  cancelLabel?: string;
  danger?: boolean;
  resolve: (ok: boolean) => void;
}

/** The confirm dialog on screen (null = none). Rendered by ConfirmDialog.svelte. */
export const confirmRequest = writable<ConfirmRequest | null>(null);

/** In-app replacement for window.confirm(). Resolves true if confirmed. */
export function confirmDialog(opts: Omit<ConfirmRequest, "resolve">): Promise<boolean> {
  return new Promise((resolve) => {
    confirmRequest.update((prev) => {
      prev?.resolve(false);
      return { ...opts, resolve };
    });
  });
}
