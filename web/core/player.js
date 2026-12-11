// A virtual panel that plays a playlist the way the device would: each
// design held for a while (25 s, or a custom page's own seconds), then a
// fade through dark to the next, never a hard cut. A custom page that plays
// back and forth does so here too. Sound starts off; turned on, it plays
// each design's tune, or the playlist's soundtrack throughout.
//
// With reduced motion the designs are still frames, there is no fade, and
// nothing advances by itself.

import { h, icon, ICONS, reducedMotion } from "./dom.js";
import { artUrl } from "./art.js";

export const HOLD_S = 25;
const FADE_MS = 700;

/** The order a page plays in: forwards, or forwards then back without repeating the ends. */
export function sequence(n, pingpong) {
  const fwd = [...Array(n).keys()];
  if (!pingpong || n < 3) return fwd;
  return fwd.concat(fwd.slice(1, -1).reverse());
}

/**
 * items: [{slug, variant, title}] (slug null: nothing to show for it).
 * Options: seconds (hold), pingpong, soundtrack (a tune id for the whole
 * list), tuneOf(item) -> tune id or null, label.
 * Returns {el, stop()}; stop() before dropping it.
 */
export function player(m, items, { seconds = HOLD_S, pingpong = false, soundtrack = null, tuneOf = (it) => it.slug, label = "Preview" } = {}) {
  const still = reducedMotion();
  const order = sequence(items.length, pingpong);
  let at = 0;
  let playing = !still && order.length > 1;
  let sound = false;
  let timer = null;
  let fading = null;
  let audio = null;
  let audioId = null;

  const screen = h("div", { class: "cp-player-screen", role: "img" });
  const veil = h("div", { class: "cp-player-veil", "aria-hidden": "true" });
  const title = h("div", { class: "cp-player-title" });
  const pos = h("span", { class: "cp-player-pos" });
  const bar = h("div", { class: "cp-player-bar", "aria-hidden": "true" });
  const fill = h("div", { class: "cp-player-fill" });
  bar.append(fill);
  const bPlay = h("button", { type: "button", class: "cp-icon-btn" });
  const bPrev = h("button", { type: "button", class: "cp-icon-btn", "aria-label": "Previous design" }, icon(ICONS.left));
  const bNext = h("button", { type: "button", class: "cp-icon-btn", "aria-label": "Next design" }, icon(ICONS.right));
  const bSound = h("button", { type: "button", class: "cp-icon-btn", "aria-label": "Sound", "aria-pressed": "false" });
  const el = h(
    "figure",
    { class: "cp-player", "aria-label": label },
    h("div", { class: "cp-player-frame" }, screen, veil),
    bar,
    h("figcaption", { class: "cp-player-controls" }, bPrev, bPlay, bNext, pos, title, bSound),
  );

  const item = () => items[order[at]];

  /** A screen reader hears a title change the person caused, never the player moving on by itself. */
  const announce = (on) => title.setAttribute("aria-live", on ? "polite" : "off");
  announce(!playing);

  function draw() {
    const it = item();
    screen.replaceChildren();
    const variants = it?.slug ? m.artOf(it.slug) : [];
    const v = variants.includes(it?.variant) ? it.variant : variants[0];
    if (v) {
      const img = h("img", { src: artUrl(it.slug, v), alt: "", decoding: "async", draggable: "false" });
      if (still) {
        img.addEventListener(
          "load",
          () => {
            const c = document.createElement("canvas");
            c.width = img.naturalWidth || 64;
            c.height = img.naturalHeight || 64;
            const g = c.getContext("2d");
            g.imageSmoothingEnabled = false;
            g.drawImage(img, 0, 0);
            if (img.isConnected) img.replaceWith(c);
          },
          { once: true },
        );
      }
      screen.append(img);
    } else {
      screen.append(h("span", { class: "cp-player-empty" }, it?.title ? "No art for this post" : "Not stored yet"));
    }
    screen.setAttribute("aria-label", it?.title || "An item with no title");
    const name = it?.title || "—";
    if (title.textContent !== name) title.textContent = name;
    pos.textContent = `${order[at] + 1} / ${items.length}`;
    bPlay.replaceChildren(icon(playing ? ICONS.pause : ICONS.play));
    bPlay.setAttribute("aria-label", playing ? "Pause" : "Play");
    bPlay.disabled = still || order.length < 2;
    bSound.replaceChildren(icon(sound ? ICONS.sound : ICONS.mute));
    bSound.title = sound ? "Sound is on" : "Sound is off";
    bSound.setAttribute("aria-pressed", String(sound));
    tune();
  }

  function tune() {
    const want = sound ? soundtrack || (item() && tuneOf(item())) : null;
    if (want === audioId) return;
    audio?.pause();
    audio = null;
    audioId = want;
    if (!want) return;
    audio = new Audio(`/tune/${encodeURIComponent(want)}`);
    audio.loop = true;
    audio.volume = 0.6;
    audio.play().catch(() => {
      /* no tune for this design, or the browser wants a click first */
    });
  }

  function schedule() {
    clearTimeout(timer);
    fill.classList.remove("cp-run");
    if (!playing) return;
    fill.style.animationDuration = `${seconds}s`;
    void fill.offsetWidth; // restart the progress animation
    fill.classList.add("cp-run");
    timer = setTimeout(() => go(at + 1, false), seconds * 1000);
  }

  function go(next, asked = true) {
    const n = order.length;
    if (!n) return;
    announce(asked);
    next = ((next % n) + n) % n;
    clearTimeout(fading);
    if (still) {
      at = next;
      draw();
      return;
    }
    veil.classList.add("cp-on");
    fading = setTimeout(() => {
      at = next;
      draw();
      veil.classList.remove("cp-on");
      schedule();
    }, FADE_MS);
  }

  bPlay.addEventListener("click", () => {
    playing = !playing;
    announce(!playing);
    draw();
    schedule();
  });
  bPrev.addEventListener("click", () => go(at - 1));
  bNext.addEventListener("click", () => go(at + 1));
  bSound.addEventListener("click", () => {
    sound = !sound;
    draw();
  });
  el.addEventListener("keydown", (e) => {
    if (e.key === "ArrowRight") go(at + 1);
    else if (e.key === "ArrowLeft") go(at - 1);
    else return;
    e.preventDefault();
  });

  function stop() {
    clearTimeout(timer);
    clearTimeout(fading);
    clearInterval(watch);
    playing = false;
    audio?.pause();
    audio = null;
    audioId = null;
  }
  // A skin replaces its view without telling the pieces inside it: once the
  // player has been on the page and leaves it, it stops itself and its sound.
  let seen = false;
  const watch = setInterval(() => {
    if (el.isConnected) seen = true;
    else if (seen) stop();
  }, 500);

  draw();
  schedule();
  return { el, stop };
}
