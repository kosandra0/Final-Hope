import { useState } from "react";

/** Each look sets the colours and its own small effect. Stored on this device only. */
export const THEMES = [
  { id: "signal", name: "Signal", about: "Green on black, the original look" },
  { id: "aqua", name: "Aqua", about: "Green and aqua blue together" },
  { id: "glitch", name: "Glitch", about: "Split colours and a shaky signal" },
  { id: "error", name: "Error", about: "Red and amber, like a system alarm" },
  { id: "hacker", name: "Hacker", about: "Pure black and phosphor green" },
  { id: "vault", name: "Vault", about: "Violet and gold, turning cipher rings" },
  { id: "intercept", name: "Intercept", about: "Violet and cyan, packets rushing past" },
  { id: "firewall", name: "Firewall", about: "Teal and blue, a hexagon shield" },
] as const;
export type ThemeId = (typeof THEMES)[number]["id"];

const KEY = "finalhope-theme";

export function savedTheme(): ThemeId {
  try {
    const found = localStorage.getItem(KEY);
    return THEMES.some((theme) => theme.id === found) ? (found as ThemeId) : "signal";
  } catch {
    return "signal";
  }
}

export function applyTheme(theme: ThemeId) {
  document.documentElement.dataset.theme = theme;
  try {
    localStorage.setItem(KEY, theme);
  } catch {
    // Private windows may refuse storage; the look still changes for now.
  }
}

export function ThemePicker() {
  const [chosen, setChosen] = useState<ThemeId>(savedTheme);
  return (
    <section aria-labelledby="theme">
      <h2 id="theme">Theme</h2>
      <div className="themes" role="radiogroup" aria-labelledby="theme">
        {THEMES.map((theme) => (
          <label key={theme.id} className="theme-card" data-look={theme.id}>
            <input
              type="radio"
              name="theme"
              value={theme.id}
              checked={chosen === theme.id}
              onChange={() => {
                setChosen(theme.id);
                applyTheme(theme.id);
              }}
            />
            <span className="swatch" aria-hidden="true">
              <i />
              <i />
              <i />
            </span>
            <span className="theme-name">{theme.name}</span>
            <span className="muted">{theme.about}</span>
          </label>
        ))}
      </div>
    </section>
  );
}
