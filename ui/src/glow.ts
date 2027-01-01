/** Lets a surface catch light where the pointer is. Pairs with the `lit` class. */
export function glow(el: HTMLElement) {
  const move = (e: PointerEvent) => {
    const box = el.getBoundingClientRect();
    el.style.setProperty("--x", `${e.clientX - box.left}px`);
    el.style.setProperty("--y", `${e.clientY - box.top}px`);
  };
  el.addEventListener("pointermove", move);
  return () => el.removeEventListener("pointermove", move);
}
