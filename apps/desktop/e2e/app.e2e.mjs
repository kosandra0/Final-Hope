// The Windows app on its own.
// Usage: node e2e/app.e2e.mjs <test build .exe> <existing temp folder>
import { mkdtempSync, readFileSync, readdirSync, rmSync } from "node:fs";
import { join } from "node:path";
import { check, finish, sleep, startWindows, removeFolders } from "./devices.mjs";

const [exe, scratch] = process.argv.slice(2);
const data = mkdtempSync(join(scratch, "profile-"));
const webview = mkdtempSync(join(scratch, "webview-"));
const start = () => startWindows(exe, data, webview, scratch);

try {
  let app = await start();
  check("first start asks for a username", await app.until("Choose a username"));
  await app.shot("1-welcome.png");
  await app.fill("input", "admin"); await app.enter();
  check("reserved name refused", await app.until("That name is reserved"));
  check("no key made for a refused name", !readdirSync(data).includes("identity.key"));
  await app.fill("input", "Pibu_Test"); await app.enter();
  check("profile created", await app.until("Short code"));
  const code = await app.js(`document.querySelector("dd.mono").textContent`);
  check("short code shown", /^([0-9A-F]{4}-){3}[0-9A-F]{4}$/.test(code));
  await app.shot("2-dashboard.png");
  await app.click("Console");
  await app.fill("input", "status"); await app.enter();
  check("console status", await app.until("ACTIVE ON THIS DEVICE"));
  await app.fill("input", "dir"); await app.enter();
  check("console refuses other commands", await app.until("Unknown command"));
  await app.shot("3-console.png");
  check("ungranted command refused", String(await app.invoke("plugin:window|close")).startsWith("refused"));
  const net = await app.js(`fetch("https://example.com").then(()=>"ALLOWED",()=>"blocked")`);
  check("web access blocked by policy", net === "blocked");
  check("only expected page errors", app.problems.every((p) => p.includes("example.com")), app.problems.filter((p) => !p.includes("example.com")).join(" "));
  await app.click("Settings"); await app.until("Change your name");
  await app.fill("input", "Renamed"); await app.enter();
  await sleep(800); check("renamed", (await app.js("document.querySelector(\".saved\").textContent")) === "Saved");
  await app.js(`document.querySelector("input[type=checkbox]").click()`); await sleep(500);
  await app.send("Emulation.setDeviceMetricsOverride", { width: 480, height: 400, deviceScaleFactor: 1, mobile: false });
  check("no sideways scrolling at the smallest size", await app.js("document.documentElement.scrollWidth<=480"));
  await app.shot("4-settings-small.png");
  const key = readFileSync(join(data, "identity.key"));
  check("key file is sealed, not raw", key.length > 100, `${key.length} bytes`);
  await app.stop();

  app = await start();
  check("restart keeps the profile", await app.until("renamed"));
  check("restart keeps the identity", (await app.js(`document.querySelector("dd.mono").textContent`)) === code);
  check("restart keeps reduced motion", (await app.js("document.documentElement.dataset.reducedMotion")) === "true");
  await app.stop();

  rmSync(join(data, "identity.key"));
  app = await start();
  check("missing key is reported", await app.until("private key file is missing"));
  check("no replacement offered or made", (await app.js(`document.querySelectorAll("button").length`)) === 0 && !readdirSync(data).includes("identity.key"));
  await app.stop();
} finally {
  removeFolders([data, webview]);
}
finish();
