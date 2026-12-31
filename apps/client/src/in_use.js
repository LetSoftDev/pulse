// Tells Pulse that somebody scrolls or types in its window: only that, not
// what. At most one message in two seconds.
let told = 0;
const use = () => {
  const now = Date.now();
  if (now - told >= 0 && now - told < 2000) return;
  told = now;
  dioxus.send(true);
};
for (const kind of ["wheel", "keydown"]) {
  document.addEventListener(kind, use, { capture: true, passive: true });
}

// The listeners live as long as the window.
await new Promise(() => {});
