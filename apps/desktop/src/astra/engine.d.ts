// Types for engine.js (from the Astra pack).
export interface Theme {
  id: string;
  name: string;
  description: string;
  shader: string;
  accent: string;
  base: string;
  font: string;
  duration: number;
  radius: number;
  motion: string;
  number: string;
}
export interface Settings {
  speed: number;
  intensity: number;
  playing: boolean;
}
export interface State extends Settings {
  theme: Theme;
  renderer: string;
}
export const themes: Theme[];
export const registry: Record<string, Theme>;
export function createEngine(
  root: HTMLElement,
  canvas: HTMLCanvasElement,
  options?: {
    initial?: string;
    storageKey?: string | null;
    maxPixels?: number;
    fps?: number;
  },
): {
  setTheme(id: string): void;
  configure(settings: Partial<Settings>): void;
  seek(phase: number): void;
  readonly theme: Theme;
  destroy(): void;
};
export type Engine = ReturnType<typeof createEngine>;
