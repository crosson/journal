import { el } from "./dom.js";

const THEMES = [
  { id: "dark", name: "Dark" },
  { id: "light", name: "Light" },
  { id: "nord", name: "Nord" },
];
const THEME_KEY = "journal-theme";
let activeTheme = "dark";

export function readTheme(storage) {
  try {
    const saved = (storage ?? globalThis.localStorage).getItem(THEME_KEY);
    return THEMES.some((theme) => theme.id === saved) ? saved : "dark";
  } catch {
    return "dark";
  }
}

export function applySavedTheme() {
  activeTheme = readTheme();
  document.documentElement.dataset.theme = activeTheme;
}

function applyTheme(theme) {
  if (!THEMES.some((entry) => entry.id === theme)) return;
  activeTheme = theme;
  document.documentElement.dataset.theme = theme;
  try {
    localStorage.setItem(THEME_KEY, theme);
  } catch {
    // The theme still applies for this session when storage is unavailable.
  }
}

export function themeSection() {
  const box = el("section", "petname-form theme-settings");
  box.append(el("h2", "", "Appearance"));
  box.append(el("p", "quiet hint", "Choose the colors for this computer."));

  const label = el("label", "theme-choice", "Theme");
  const choice = el("select", "");
  for (const theme of THEMES) {
    const option = el("option", "", theme.name);
    option.value = theme.id;
    choice.append(option);
  }
  choice.value = activeTheme;
  choice.addEventListener("change", () => applyTheme(choice.value));
  label.append(choice);
  box.append(label);
  return box;
}
