// A design's art: the animated preview from the owner's art folders, served
// by /art/<variant>/<slug>. Pixels stay square. With reduced motion the first
// frame is shown still. A design with no art gets a placeholder that says so,
// never a broken image.

import { h, reducedMotion } from "./dom.js";

export const artUrl = (slug, variant = "art") => `/art/${encodeURIComponent(variant)}/${encodeURIComponent(slug)}`;

/** Draw the image's current (first) frame onto a canvas, for reduced motion. */
function still(img) {
  const c = document.createElement("canvas");
  c.width = img.naturalWidth || 64;
  c.height = img.naturalHeight || 64;
  c.className = img.className;
  c.setAttribute("role", "img");
  if (img.alt) c.setAttribute("aria-label", img.alt);
  const g = c.getContext("2d");
  g.imageSmoothingEnabled = false;
  g.drawImage(img, 0, 0);
  return c;
}

/**
 * The art of a design as an element. m is the model (for which variants
 * exist). Options: variant ("art" or "face"), alt, cls, hoverFace (show the
 * clock face on hover when there is one), label (placeholder text).
 */
export function artImg(m, slug, { variant = "art", alt = "", cls = "", hoverFace = false, label = "No art yet", eager = false } = {}) {
  const have = slug ? m.artOf(slug) : [];
  const v = have.includes(variant) ? variant : have[0];
  const box = h("span", { class: `cp-art ${cls}`.trim() });
  if (!v) {
    box.classList.add("cp-art-none");
    box.append(h("span", { class: "cp-art-label" }, label));
    return box;
  }
  const img = h("img", {
    src: artUrl(slug, v),
    alt,
    loading: eager ? "eager" : "lazy",
    decoding: "async",
    draggable: "false",
  });
  img.addEventListener("error", () => {
    box.classList.add("cp-art-none");
    box.replaceChildren(h("span", { class: "cp-art-label" }, label));
  });
  if (reducedMotion()) {
    img.addEventListener("load", () => img.isConnected && img.replaceWith(still(img)), { once: true });
  }
  box.append(img);
  if (hoverFace && v === "art" && have.includes("face") && !reducedMotion()) {
    const face = artUrl(slug, "face");
    const art = img.src;
    box.addEventListener("pointerenter", () => (img.src = face));
    box.addEventListener("pointerleave", () => (img.src = art));
    box.classList.add("cp-art-has-face");
  }
  return box;
}
