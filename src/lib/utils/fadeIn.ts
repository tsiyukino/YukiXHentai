/**
 * Svelte action: fade an <img> in once it has decoded, instead of popping in.
 * Adds the `loaded` class on load (or immediately when already cached).
 * Pair with CSS: `img.fade-in { opacity: 0; transition: opacity .2s } img.fade-in.loaded { opacity: 1 }`.
 */
export function fadeIn(node: HTMLImageElement) {
  const mark = () => node.classList.add("loaded");
  const check = () => {
    if (node.complete && node.naturalWidth > 0) mark();
  };
  node.classList.add("fade-in");
  node.addEventListener("load", mark);
  check();
  return {
    update() {
      node.classList.remove("loaded");
      check();
    },
    destroy() {
      node.removeEventListener("load", mark);
    },
  };
}
