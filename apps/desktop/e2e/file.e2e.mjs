// Sending files both ways between the Windows app and the phone.
// It saves one file in the phone's real Downloads, under a random name, and deletes it again.
// Usage: node e2e/file.e2e.mjs <test build .exe> <existing temp folder> <wifi|bluetooth>
import { createHash, randomBytes } from "node:crypto";
import { existsSync, mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { adb, check, finish, inApp, resetPhone, sh, sleep, startPhone, startWindows, TEST_APP, removeFolders } from "./devices.mjs";

const [exe, scratch, kind] = process.argv.slice(2);
const wifi = kind === "wifi";
const command = wifi ? "set_lan" : "set_bluetooth";
const [data, webview, files] = ["data", "webview", "files"].map((name) => mkdtempSync(join(scratch, `file-${name}-`)));
const tag = randomBytes(4).toString("hex");
const snapshot = (app) => app.invoke("load");
const eventually = async (test, seconds = 60) => {
  for (let i = 0; i < seconds * 5; i++) { if (await test()) return true; await sleep(200); }
  return false;
};
const sha = (bytes) => createHash("sha256").update(bytes).digest("hex");
const last = async (app) => {
  const person = (await snapshot(app)).conversations[0];
  return (await app.invoke("messages", { limit: 500, id: person.id })).filter((m) => m.file).at(-1);
};
const state = (app, wanted, seconds) => eventually(async () => (await last(app))?.file.state === wanted, seconds);
const make = (name, size) => {
  const bytes = randomBytes(size);
  const path = join(files, name);
  writeFileSync(path, bytes);
  return { name, path, bytes };
};
/** What the person does in the system's file window, which a test can't reach. */
const choose = async (app, path) => {
  const { result } = await app.send("Runtime.evaluate", { expression: `document.querySelector("input[aria-label='File to send']")` });
  await app.send("DOM.setFileInputFiles", { files: [path], objectId: result.objectId });
};

resetPhone();
let pc, phone;
try {
  [pc, phone] = [await startWindows(exe, data, webview, scratch), await startPhone(scratch)];
  for (const [app, name] of [[pc, "pc_user"], [phone, "phone_user"]]) {
    await app.until("Choose a username");
    await app.invoke("create_profile", { username: name });
  }
  for (const app of [phone, pc]) await app.invoke(command, { enabled: true });
  check("linked", await eventually(async () => (await snapshot(pc)).nearby.length === 1 && (await snapshot(phone)).nearby.length === 1));
  for (const [app, name] of [[phone, "pc_user"], [pc, "phone_user"]]) { await app.until(`Add ${name}`); await app.click(`Add ${name}`); await sleep(1000); }

  // From the PC to the phone.
  const first = make(`finalhope-test-${tag}.bin`, wifi ? 40_000_000 : 300_000);
  await choose(pc, first.path);
  check("the PC asks before sending", await pc.until(`Send ${first.name}`));
  await pc.shot(`f1-send-${kind}.png`);
  await pc.click("Send file");
  check("the phone is asked", await phone.until("Wants to send you this file", 60));
  await sleep(1000);
  check("nothing arrives before that", inApp("ls files 2>/dev/null; ls data/files").split(/\s+/).every((f) => !f.startsWith("in-")));
  check("the PC waits", await pc.until("Waiting for them to accept"));
  phone.shot(`f2-offer-${kind}.png`);
  check("no sideways scrolling", await phone.js("document.documentElement.scrollWidth<=innerWidth"));
  check("touch targets are at least 48px high", await phone.js(`[...document.querySelectorAll("button,summary,input")].filter(e=>e.offsetParent).every(e=>e.getBoundingClientRect().height>=48)`));

  let began = Date.now();
  await phone.press("Accept file");
  check("it starts", await eventually(async () => (await last(phone)).file.done > 0, 30));
  await pc.invoke(command, { enabled: false });
  check("a lost link shows", await phone.until("Waiting to connect", 60));
  const before = (await last(phone)).file;
  check("it stopped part of the way", before.state === "getting" && before.done < first.bytes.length, `${before.done} of ${first.bytes.length}`);
  phone.shot(`f3-waiting-${kind}.png`);
  began = Date.now();
  await pc.invoke(command, { enabled: true });
  check("it goes on", await eventually(async () => (await last(phone)).file.done > before.done, 60));
  check("and never starts again", (await last(phone)).file.done >= before.done);
  const moving = Date.now();
  const from = (await last(phone)).file.done;
  const asked = Date.now();
  check("messages pass meanwhile", (await pc.invoke("send_text", { id: (await snapshot(pc)).conversations[0].id, text: "meanwhile" })) === "ALLOWED" && await phone.until("meanwhile", 8), `${Date.now() - asked} ms`);
  check("the phone has all of it", await state(phone, "received", 180), `${Math.round((first.bytes.length - from) / (Date.now() - moving))} KB/s, ${Date.now() - began} ms with connecting`);
  check("the PC knows", await state(pc, "received", 30));
  check("the PC keeps no copy", !existsSync(join(data, "files")) || (await eventually(() => import("node:fs").then((fs) => fs.readdirSync(join(data, "files")).length === 0), 5)));

  // The buttons move when the page shows the new state, so wait for it before tapping.
  await phone.until("Received and checked");
  await sleep(1000);
  await phone.press("Save on phone");
  check("the phone says where it is", await phone.until(`Saved in Downloads as ${first.name}`, 60));
  phone.shot(`f4-saved-${kind}.png`);
  check("the saved file is the same", sh(`sha256sum /sdcard/Download/${first.name}`).startsWith(sha(first.bytes)));

  // From the phone to the PC.
  const second = make("photo.jpg", wifi ? 5_000_000 : 100_000);
  adb("push", second.path, `/data/local/tmp/${first.name}`);
  inApp(`cp /data/local/tmp/${first.name} cache/photo.jpg`);
  await phone.attach("File");
  check("the phone's file window opens", await eventually(() => /documentsui|PickActivity|FilePick|fileexplorer|ChooserActivity|ResolverActivity/i.test(sh("dumpsys activity activities | grep -m1 mResumedActivity || true")), 10), sh("dumpsys activity activities | grep -m1 mResumedActivity || true"));
  phone.shot(`f5-window-${kind}.png`);
  await eventually(() => { const here = sh("dumpsys activity activities | grep -m1 mResumedActivity || true").includes(TEST_APP); if (!here) sh("input keyevent 4"); return here; }, 10);
  await sleep(1000);
  await choose(phone, `/data/user/0/${TEST_APP}/cache/photo.jpg`);
  check("the phone asks before sending", await phone.until("Send photo.jpg"));
  phone.shot(`f6-send-${kind}.png`);
  began = Date.now();
  await phone.press("Send file");
  // A picture up to 5 MB from a contact starts arriving by itself (1.5.0); a larger one asks.
  const auto = second.bytes.length <= 5 * 1024 * 1024;
  check(auto ? "the PC gets it without asking" : "the PC is asked", await pc.until("photo.jpg", 60) && await pc.until(auto ? (t) => !t.includes("Wants to send you this file") : "Wants to send you this file"), `${Date.now() - began} ms to prepare`);
  if (!auto) await pc.click("Accept file");
  began = Date.now();
  check("the PC has all of it", await state(pc, "received", 120), `${Math.round(second.bytes.length / (Date.now() - began))} KB/s`);
  check("a wrong ending is noticed", await pc.until("doesn't match the ending"));
  await pc.click("Save");
  check("the PC says where it is", await pc.until("Saved in Downloads as photo.jpg"));
  check("the saved file is the same", sha(readFileSync(join(data, "photo.jpg"))) === sha(second.bytes));
  check("Windows knows it came from someone else", readFileSync(join(data, "photo.jpg:Zone.Identifier"), "utf8").includes("ZoneId=3"));
  await pc.shot(`f7-pc-${kind}.png`);

  // Declined, and one that is too large for Bluetooth.
  const third = make("page.html", wifi ? 1000 : 3_000_000);
  await choose(pc, third.path);
  await pc.until("Send page.html");
  await pc.click("Send file");
  check("a risky kind is marked", await phone.until("can run a program", 30));
  if (!wifi) {
    await phone.press("Accept file");
    check("a large file waits for Wi-Fi", await phone.until("Too large for Bluetooth"));
    await sleep(2000);
    check("nothing of it arrived", (await last(phone)).file.done === 0);
    await phone.press("Cancel file");
  } else await phone.press("Decline");
  check("the PC knows it was declined", await state(pc, "declined", 30));
  await phone.invoke("delete_messages", { id: (await snapshot(phone)).conversations[0].id });
  check("deleting leaves no files in the app", inApp("ls data/files") === "");
  for (const [app, name] of [[pc, "PC"], [phone, "phone"]]) check(`no page errors on the ${name}`, app.problems.length === 0, app.problems.join(" "));
} finally {
  await pc?.stop(); await phone?.stop();
  const name = `finalhope-test-${tag}.bin`;
  sh(`content delete --uri content://media/external/downloads --where "_display_name='${name}'"; rm -f /sdcard/Download/${name} /data/local/tmp/${name}`);
  check("the test file is gone from Downloads", sh(`ls /sdcard/Download/${name} 2>/dev/null || true`) === "");
  resetPhone();
  removeFolders([data, webview, files]);
}
finish();
