// jsdom has no matchMedia. These tests run without motion and with a mouse.
globalThis.matchMedia ??= ((query: string) => ({ matches: query.includes("reduced-motion") })) as typeof matchMedia;
