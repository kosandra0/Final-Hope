import { expect, test } from "vitest";
import capability from "../src-tauri/capabilities/main.json";
import build from "../src-tauri/build.rs?raw";
import lib from "../src-tauri/src/lib.rs?raw";
import api from "./api.ts?raw";

const all = (text: string, pattern: RegExp) => [...text.matchAll(pattern)].map((match) => match[1]!).sort();

// Other tests answer commands themselves, so only this one notices a command the real app would refuse.
test("every command the pages use exists and is allowed", () => {
  const registered = all(/generate_handler!\[([^\]]*)\]/.exec(lib)![1]!, /(\w+)/g);
  expect(all(/commands\(&\[([^\]]*)\]/.exec(build)![1]!, /"(\w+)"/g)).toEqual(registered);
  const allowed = capability.permissions.filter((name) => name.startsWith("allow-"));
  expect(allowed.map((name) => name.slice(6).replaceAll("-", "_")).sort()).toEqual(registered);
  const used = all(api, /invoke(?:<[^(]*>)?\(\s*"(\w+)"/g);
  expect(used.length).toBeGreaterThan(30);
  expect(used.filter((name) => !registered.includes(name))).toEqual([]);
});
