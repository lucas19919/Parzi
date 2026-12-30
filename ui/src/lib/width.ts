/** Tells `set` an element's inner width as it changes. Svelte's own binding puts a hidden frame
 *  in the element, which loads again each time the element is moved. */
export function width(node: HTMLElement, set: (px: number) => void) {
  const ro = new ResizeObserver(() => set(node.clientWidth));
  ro.observe(node);
  return {
    update: (next: (px: number) => void) => void (set = next),
    destroy: () => ro.disconnect(),
  };
}
