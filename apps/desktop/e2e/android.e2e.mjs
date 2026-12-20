// The phone app on its own, using the separate test copy
// (build with "npm run android:test-copy"). The phone must be unlocked.
// Usage: node e2e/android.e2e.mjs <existing folder for screenshots>
import { check, finish, inApp, phoneFiles, resetPhone, sh, sleep, startPhone } from "./devices.mjs";

const scratch = process.argv[2];
const start = () => startPhone(scratch);
const keyPath = () => phoneFiles().find((f) => f.endsWith("/identity.key"));
const code = (app) => app.js(`document.querySelector("dd.mono").textContent`);

resetPhone();
try {
  let app = await start();
  check("first start asks for a username", await app.until("Choose a username"));
  app.shot("a1-welcome.png");
  await app.type("admin");
  check("keyboard leaves the field visible", await app.js("(()=>{const r=document.activeElement.getBoundingClientRect();return r.top>=0&&r.bottom<=innerHeight})()"));
  app.shot("a2-keyboard.png");
  app.enter();
  check("reserved name refused", await app.until("That name is reserved"));
  check("no key made for a refused name", !keyPath());
  await app.type("Redmi_Test"); app.enter();
  check("profile created", await app.until("Short code"));
  const original = await code(app);
  check("short code shown", /^([0-9A-F]{4}-){3}[0-9A-F]{4}$/.test(original));
  await app.hideKeyboard();
  app.shot("a3-dashboard.png");
  const path = keyPath();
  check("key file is the sealed size (12+32+16)", inApp(`wc -c < ${path}`) === "60");
  await app.press("Console");
  await app.type("status"); app.enter();
  check("console status", await app.until("ACTIVE ON THIS DEVICE"));
  await app.type("dir"); app.enter();
  check("console refuses other commands", await app.until("Unknown command"));
  app.shot("a4-console.png");
  check("ungranted command refused", String(await app.invoke("plugin:window|close")).startsWith("refused"));
  check("web access blocked", (await app.js(`fetch("https://example.com").then(()=>"ALLOWED",()=>"blocked")`)) === "blocked");
  check("only expected page errors", app.problems.every((p) => p.includes("example.com")), app.problems.filter((p) => !p.includes("example.com")).join(" "));
  await app.hideKeyboard();
  await app.press("Settings"); await app.until("Change your name");
  await app.type("Renamed"); app.enter(); await sleep(1000);
  check("renamed", (await app.js(`document.querySelector(".saved").textContent`)) === "Saved");
  await app.hideKeyboard();
  await app.tap(`document.querySelector("input[type=checkbox]")`);
  check("no sideways scrolling", await app.js("document.documentElement.scrollWidth<=innerWidth"));
  check("touch targets are at least 48px high", await app.js(`[...document.querySelectorAll("button,.check")].every(e=>e.getBoundingClientRect().height>=48)`));
  app.shot("a5-settings.png");

  app.close(); sh("input keyevent 4"); await sleep(1500);
  app = await start();
  check("back, then reopen, keeps the profile", (await app.until("renamed")) && (await code(app)) === original);
  await app.stop();
  app = await start();
  check("a full restart keeps the identity", (await app.until("renamed")) && (await code(app)) === original);
  check("a full restart keeps reduced motion", (await app.js("document.documentElement.dataset.reducedMotion")) === "true");
  await app.stop();

  // The byte can be an "x" already, and then "y" changes it.
  const put = (letter) => inApp(`printf ${letter} | dd of=${path} bs=1 seek=30 conv=notrunc 2>/dev/null; cmp -s ${path} ${path}.bak || echo changed`);
  inApp(`cp ${path} ${path}.bak`);
  check("the key file was damaged", put("x") === "changed" || put("y") === "changed");
  app = await start();
  check("a changed key file is refused", await app.until("could not unlock the private key"));
  check("no replacement offered", (await app.js(`document.querySelectorAll("button").length`)) === 0);
  await app.stop();
  inApp(`cp ${path}.bak ${path}`);
  app = await start();
  check("the original key file works again", (await app.until("renamed")) && (await code(app)) === original);
  await app.stop();
  inApp(`rm ${path} ${path}.bak`);
  app = await start();
  check("a missing key is reported and not replaced", (await app.until("private key file is missing")) && !keyPath());
  await app.stop();
} finally {
  resetPhone();
}
finish();
