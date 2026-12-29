// Filming only, never shipped: stage.py puts this in front of a page's own
// scripts. It slows the page's clock and animations by the number in
// film-speed.txt, so that every frame can be caught; sped up again afterwards
// the motion is the page's own.
(() => {
  let k = 1;
  const real = performance.now.bind(performance);
  let from = real();
  let at = from;
  const now = () => at + (real() - from) / k;
  Object.defineProperty(performance, 'now', { value: now, configurable: true });
  const frame = window.requestAnimationFrame.bind(window);
  window.requestAnimationFrame = (f) => frame(() => f(now()));
  const later = window.setTimeout.bind(window);
  const every = window.setInterval.bind(window);
  window.setTimeout = (f, ms = 0, ...rest) => later(f, ms * k, ...rest);
  window.setInterval = (f, ms = 0, ...rest) => every(f, ms * k, ...rest);
  const slowed = new WeakMap();
  const tick = () => {
    for (const a of document.getAnimations()) {
      const own = slowed.get(a) ?? a.playbackRate;
      slowed.set(a, own);
      if (Math.abs(a.playbackRate - own / k) > 1e-6) a.playbackRate = own / k;
    }
    frame(tick);
  };
  frame(tick);
  every(async () => {
    try {
      const next = Number((await (await fetch('/film-speed.txt', { cache: 'no-store' })).text()).trim());
      if (next > 0 && next !== k) {
        at = now();
        from = real();
        k = next;
      }
    } catch {
      /* no file: as fast as ever */
    }
  }, 150);
})();
