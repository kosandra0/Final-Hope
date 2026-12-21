// Search adds a nearby person who isn't a contact yet, and "Share code" opens Android's share sheet: in the real apps.
// The PC is the nearby person, over local Wi-Fi. The phone's test app is emptied at the end.
// Usage: node e2e/share-search.e2e.mjs <test build .exe> <existing temp folder>
// Names must be pc_user and phone_user: devices.mjs hides every other nearby device, which may be a real person's.
import { mkdtempSync } from "node:fs";
import { join } from "node:path";
import { check, finish, removeFolders, resetPhone, sh, sleep, startPhone, startWindows } from "./devices.mjs";

const [exe, scratch] = process.argv.slice(2);
const [data, webview] = ["data", "webview"].map((name) => mkdtempSync(join(scratch, `share-${name}-`)));
const snapshot = (app) => app.invoke("load");
const eventually = async (test, seconds = 60) => {
  for (let i = 0; i < seconds * 5; i++) { if (await test()) return true; await sleep(200); }
  return false;
};
/** The activity in front. While the share sheet is open, it isn't the app's own. */
const front = () => (sh("dumpsys activity activities | grep -m1 mResumedActivity").match(/\{\S+ \S+ (\S+)/) ?? [])[1] ?? "";

resetPhone();
let pc, phone;
try {
  [pc, phone] = [await startWindows(exe, data, webview, scratch), await startPhone(scratch)];
  await pc.until("Choose a username");
  await pc.invoke("create_profile", { username: "pc_user" });
  // The phone's profile is made on its screen, as a person does: a profile made
  // only through the backend sends no change, so the page would stay on this form.
  await phone.until("Choose a username");
  await phone.type("phone_user");
  await phone.hideKeyboard();
  await phone.press("Create identity");
  check("the phone shows its dashboard", await phone.until("Your identity", 30));
  for (const app of [pc, phone]) await app.invoke("set_lan", { enabled: true });
  const found = await eventually(async () => (await snapshot(phone)).nearby.some((n) => n.username === "pc_user"), 120);
  check("the PC is nearby", found);
  if (!found) {
    // Each side's steps of its recent connections, without names.
    for (const [app, name] of [[phone, "phone"], [pc, "PC"]]) console.log(`${name} links:\n${(await app.invoke("run_console", { input: "links" }))?.text}`);
  }
  check("but not a contact", (await snapshot(phone)).conversations.length === 0);

  // Search finds the nearby stranger and offers Add. "pc": adb can't type every character.
  await phone.press("Messages");
  await phone.type("pc", "input[type=search]");
  // The keyboard stays open: Escape, which hides it, also empties a search box.
  const addButton = `document.querySelector('[aria-label="Add pc_user"]')`;
  check("search offers Add", await eventually(() => phone.js(`${addButton} !== null`), 15));
  check("and doesn't also say it found nothing", (await phone.js(`document.body.textContent.includes("Nothing found")`)) === false);
  phone.shot("s1-search.png");
  await phone.tap(addButton);
  check("Add makes a contact", await eventually(async () => (await snapshot(phone)).conversations.some((c) => c.username === "pc_user"), 30));
  check("and opens the chat", await eventually(() => phone.js(`document.querySelector(".chat") !== null`), 10));
  phone.shot("s2-added.png");

  // Share code opens the system share sheet.
  await phone.invoke("set_internet", { enabled: true });
  await phone.press("Dashboard");
  check("a code to share", await eventually(async () => Boolean((await snapshot(phone)).code), 60));
  await phone.press("Share code");
  check("the share sheet opens", await eventually(() => !front().startsWith("app.finalhope.messenger.test/"), 10), front());
  phone.shot("s3-share.png");
  sh("input keyevent 4");
  await sleep(800);
  check("back in the app", await eventually(() => phone.js(`document.querySelector("nav[aria-label=Main]") !== null`), 10));
} catch (error) {
  check("no unexpected error", false, String(error?.stack ?? error));
} finally {
  await phone?.stop();
  await pc?.stop();
  resetPhone();
  removeFolders([data, webview]);
}
finish();
