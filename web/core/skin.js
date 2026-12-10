// The three skins and the light/dark choice, remembered in this browser.
// Every skin reads the same documents and the same addresses; only the look
// and the layout differ.

export const SKINS = [
  { id: "gallery", name: "Gallery", note: "The art leads, numbers beside it" },
  { id: "console", name: "Console", note: "A dense workspace of tables and charts" },
  { id: "panel", name: "Panel", note: "Each design on the device, numbers as read-outs" },
];
export const DEFAULT_SKIN = "gallery";
export const THEMES = ["system", "light", "dark"];

const read = (k) => {
  try {
    return localStorage.getItem(k);
  } catch {
    return null;
  }
};
const write = (k, v) => {
  try {
    localStorage.setItem(k, v);
  } catch {
    /* private mode: the choice lasts this page only */
  }
};

export const skinId = () => {
  const v = read("portal.skin");
  return SKINS.some((s) => s.id === v) ? v : DEFAULT_SKIN;
};
export const setSkinId = (id) => write("portal.skin", id);

export const themeChoice = () => {
  const v = read("portal.theme");
  return THEMES.includes(v) ? v : "system";
};

const dark = window.matchMedia?.("(prefers-color-scheme: dark)");
/** The theme in force: the choice, or the system's when the choice is "system". */
export const theme = () => {
  const c = themeChoice();
  return c === "system" ? (dark?.matches ? "dark" : "light") : c;
};

export function applyTheme() {
  document.documentElement.dataset.theme = theme();
  document.documentElement.style.colorScheme = theme();
}

export function setTheme(choice) {
  write("portal.theme", choice);
  applyTheme();
  window.dispatchEvent(new CustomEvent("cp:theme", { detail: theme() }));
}

dark?.addEventListener?.("change", () => {
  if (themeChoice() === "system") setTheme("system");
});
