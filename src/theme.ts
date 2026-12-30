import type { BordaConfig } from "./types";

export interface ThemePreset {
  id: string;
  name: string;
  description: string;
  surfaceRgb: string;
  elevatedRgb: string;
  sidebarRgb: string;
  borderColor: string;
  cardBorderColor: string;
  defaultAccent: string;
  previewSwatches: [string, string, string];
}

export const THEME_PRESETS: ThemePreset[] = [
  {
    id: "abyss",
    name: "Borda Abyss",
    description: "Névoa subaquática + halftone na cor de destaque sobre preto puro",
    surfaceRgb: "0, 0, 0",
    elevatedRgb: "10, 10, 12",
    sidebarRgb: "0, 0, 0",
    borderColor: "#1b1b1f",
    cardBorderColor: "#16161a",
    defaultAccent: "#38bdf8",
    previewSwatches: ["#000000", "#16161a", "#38bdf8"],
  },
  {
    id: "oled",
    name: "OLED Puro",
    description: "Preto absoluto #000000 sem textura atmosférica",
    surfaceRgb: "0, 0, 0",
    elevatedRgb: "10, 10, 12",
    sidebarRgb: "0, 0, 0",
    borderColor: "#1b1b1f",
    cardBorderColor: "#16161a",
    defaultAccent: "#f4f4f5",
    previewSwatches: ["#000000", "#16161a", "#f4f4f5"],
  },
  {
    id: "noctalia",
    name: "Noctalia",
    description: "Preto profundo com tintura índigo e violeta",
    surfaceRgb: "10, 11, 16",
    elevatedRgb: "18, 20, 29",
    sidebarRgb: "7, 8, 12",
    borderColor: "#202231",
    cardBorderColor: "#1b1d2a",
    defaultAccent: "#a78bfa",
    previewSwatches: ["#0a0b10", "#1b1d2a", "#a78bfa"],
  },
  {
    id: "catppuccin",
    name: "Catppuccin Mocha",
    description: "Carvão noturno com malva pastel",
    surfaceRgb: "17, 17, 27",
    elevatedRgb: "26, 26, 40",
    sidebarRgb: "13, 13, 21",
    borderColor: "#262638",
    cardBorderColor: "#222234",
    defaultAccent: "#cba6f7",
    previewSwatches: ["#11111b", "#222234", "#cba6f7"],
  },
  {
    id: "nord",
    name: "Nord Polar",
    description: "Ardósia escura ártica com azul glacial",
    surfaceRgb: "18, 22, 31",
    elevatedRgb: "26, 32, 44",
    sidebarRgb: "14, 17, 24",
    borderColor: "#263042",
    cardBorderColor: "#212a3a",
    defaultAccent: "#88c0d0",
    previewSwatches: ["#12161f", "#212a3a", "#88c0d0"],
  },
  {
    id: "rosepine",
    name: "Rosé Pine",
    description: "Roxo crepuscular escuro com rosé",
    surfaceRgb: "18, 16, 27",
    elevatedRgb: "27, 24, 41",
    sidebarRgb: "14, 12, 21",
    borderColor: "#2a263f",
    cardBorderColor: "#242038",
    defaultAccent: "#ebbcba",
    previewSwatches: ["#12101b", "#242038", "#ebbcba"],
  },
  {
    id: "gruvbox",
    name: "Gruvbox Ember",
    description: "Carvão aquecido escuro com âmbar",
    surfaceRgb: "20, 22, 23",
    elevatedRgb: "30, 31, 30",
    sidebarRgb: "15, 17, 18",
    borderColor: "#2d2c29",
    cardBorderColor: "#272624",
    defaultAccent: "#fe8019",
    previewSwatches: ["#141617", "#272624", "#fe8019"],
  },
];

export const ACCENT_SWATCHES = [
  { name: "Pure White", hex: "#f4f4f5" },
  { name: "Warm Bone", hex: "#e7e5e4" },
  { name: "Noctalia Violet", hex: "#a78bfa" },
  { name: "Ice Cyan", hex: "#38bdf8" },
  { name: "Sage Emerald", hex: "#34d399" },
  { name: "Dusty Rose", hex: "#fb7185" },
  { name: "Amber Gold", hex: "#fbbf24" },
  { name: "Ember Coral", hex: "#fb923c" },
];

export function hexToRgbTuple(hex: string): [number, number, number] {
  const clean = hex.replace("#", "").trim();
  const full =
    clean.length === 3
      ? clean
          .split("")
          .map((c) => c + c)
          .join("")
      : clean;
  const n = parseInt(full, 16);
  if (Number.isNaN(n) || full.length !== 6) return [244, 244, 245];
  return [(n >> 16) & 255, (n >> 8) & 255, n & 255];
}

export function getContrastTextOnHex(hex: string): string {
  const [r, g, b] = hexToRgbTuple(hex);
  const luminance = (0.299 * r + 0.587 * g + 0.114 * b) / 255;
  return luminance > 0.62 ? "#000000" : "#ffffff";
}

export function getThemePreset(id: string): ThemePreset {
  return THEME_PRESETS.find((t) => t.id === id) ?? THEME_PRESETS[0];
}

export function applyThemeCssVars(config: BordaConfig) {
  const preset = getThemePreset(config.themePreset);
  const opacity = Math.max(0.65, Math.min(1, config.surfaceOpacity ?? 1));
  const accent = config.accentColor || preset.defaultAccent;
  const [ar, ag, ab] = hexToRgbTuple(accent);
  const accentFg = getContrastTextOnHex(accent);

  const borderColor =
    preset.id === "abyss"
      ? `color-mix(in srgb, ${accent} 16%, #18181c)`
      : preset.borderColor;
  const cardBorderColor =
    preset.id === "abyss"
      ? `color-mix(in srgb, ${accent} 10%, #141418)`
      : preset.cardBorderColor;

  const root = document.documentElement.style;
  document.documentElement.dataset.theme = preset.id;
  root.setProperty("--borda-surface-rgb", preset.surfaceRgb);
  root.setProperty("--borda-elevated-rgb", preset.elevatedRgb);
  root.setProperty("--borda-sidebar-rgb", preset.sidebarRgb);
  root.setProperty("--borda-border", borderColor);
  root.setProperty("--borda-card-border", cardBorderColor);
  root.setProperty("--borda-surface-opacity", String(opacity));
  root.setProperty("--borda-accent", accent);
  root.setProperty("--borda-accent-rgb", `${ar}, ${ag}, ${ab}`);
  root.setProperty("--borda-accent-fg", accentFg);
  root.setProperty("--borda-radius", `${config.cornerRadius ?? 16}px`);
}
