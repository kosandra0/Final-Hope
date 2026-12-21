// A backup made on each device opens again on a freshly emptied app: identity, contacts and messages,
// with every connection off. Wrong passphrases change nothing. Measures the time on the phone.
// Usage: node e2e/backup.e2e.mjs <test build .exe> <existing temp folder>
import { mkdtempSync, readFileSync, readdirSync } from "node:fs";
import { join } from "node:path";
import { adb, check, TEST_APP, finish, removeFolders, resetPhone, sh, sleep, startPhone, startWindows } from "./devices.mjs";

const [exe, scratch] = process.argv.slice(2);
const folders = ["data", "webview", "data2", "webview2"].map((name) => mkdtempSync(join(scratch, `backup-${name}-`)));
const [data, webview, data2, webview2] = folders;
const WORDS = "river lamp seven doors";
const snapshot = (app) => app.invoke("load");
const eventually = async (test, seconds = 60) => {
  for (let i = 0; i < seconds * 5; i++) { if (await test()) return true; await sleep(200); }
  return false;
};
const texts = async (app) => {
  const id = (await snapshot(app)).conversations[0]?.id;
  return id ? (await app.invoke("messages", { limit: 50, id })).map((m) => m.text) : [];
};
const refused = async (app, file, words) => {
  // The helper returns "refused: <code>" instead of throwing.
  const answer = await app.invoke("restore_backup", { file, passphrase: words }).catch((code) => `refused: ${code}`);
  return typeof answer === "string" ? answer : "restored";
};

// Through Android's list of downloads, so it forgets them too. Only the test app's own backups.
const forgetBackups = () => sh(`content delete --uri content://media/external/downloads --where "_display_name LIKE 'finalhope-backup-%' AND (owner_package_name='${TEST_APP}' OR owner_package_name IS NULL)"`);
forgetBackups();
resetPhone();
let pc, phone;
try {
  [pc, phone] = [await startWindows(exe, data, webview, scratch), await startPhone(scratch)];
  for (const [app, name] of [[pc, "pc_user"], [phone, "phone_user"]]) {
    await app.until("Choose a username");
    await app.invoke("create_profile", { username: name });
    await app.invoke("set_lan", { enabled: true });
  }
  check("linked", await eventually(async () => (await snapshot(pc)).nearby.length === 1 && (await snapshot(phone)).nearby.length === 1, 120));
  for (const app of [pc, phone]) await app.invoke("add_contact", { id: (await snapshot(app)).nearby[0].id });
  await eventually(async () => (await snapshot(pc)).conversations[0]?.relationship === "added");
  await pc.invoke("send_text", { id: (await snapshot(pc)).conversations[0].id, text: "before the backup" });
  check("a message to keep", await eventually(async () => (await texts(phone)).includes("before the backup")));
  const keys = { pc: (await snapshot(pc)).session.profile.short_code, phone: (await snapshot(phone)).session.profile.short_code };

  // The phone: make it, empty the app, restore it.
  let began = Date.now();
  const name = await phone.invoke("export_backup", { passphrase: WORDS });
  check("the phone saves a backup", /^finalhope-backup-\d{4}-\d\d-\d\d.*\.fhb$/.test(name), `${name} in ${Date.now() - began} ms`);
  const onPhone = adb("exec-out", "cat", `/sdcard/Download/${name}`);
  check("it is in Downloads and sealed", onPhone.length > 1000 && onPhone.subarray(0, 18).toString() === "FINAL-HOPE backup\n" && !onPhone.includes("before the backup") && !onPhone.includes("phone_user"), `${onPhone.length} bytes`);
  await phone.stop();
  resetPhone();
  phone = await startPhone(scratch);
  await phone.until("Restore from a backup");
  const file = onPhone.toString("base64");
  const wrong = await refused(phone, file, "river lamp seven doorz");
  check("a wrong passphrase is refused on the phone", wrong.includes("backup_wrong"), wrong);
  check("and nothing was made", (await snapshot(phone)).session.state === "needs_profile");
  began = Date.now();
  const back = await phone.invoke("restore_backup", { file, passphrase: WORDS });
  check("the phone restores it", back.session.state === "ready" && back.session.profile.username === "phone_user", `${Date.now() - began} ms`);
  check("same identity", back.session.profile.short_code === keys.phone);
  check("its messages are back", (await texts(phone)).includes("before the backup"));
  check("every connection is off", back.lan === "off" && back.bluetooth === "off" && back.internet === "off", `${back.lan} ${back.bluetooth} ${back.internet}`);
  phone.shot("b1-restored.png");

  // The PC: the same into a second, empty data folder.
  const made = await pc.invoke("export_backup", { passphrase: WORDS });
  const sealed = readFileSync(join(data, made));
  await pc.stop();
  pc = await startWindows(exe, data2, webview2, scratch);
  await pc.until("Restore from a backup");
  const damaged = await refused(pc, Buffer.from(sealed.subarray(0, sealed.length - 9)).toString("base64"), WORDS);
  check("a damaged file is refused on the PC", damaged.includes("backup_wrong"), damaged);
  const restored = await pc.invoke("restore_backup", { file: sealed.toString("base64"), passphrase: WORDS });
  check("the PC restores it", restored.session.profile.short_code === keys.pc && (await texts(pc)).includes("before the backup"));
  check("no temporary files are left", readdirSync(data2).every((f) => !f.includes("backup-")), readdirSync(data2).join(" "));

  // Both restored devices find each other again once Wi-Fi is turned on.
  for (const app of [pc, phone]) await app.invoke("set_lan", { enabled: true });
  check("they link again", await eventually(async () => (await snapshot(pc)).nearby.length === 1, 120));
  await phone.invoke("send_text", { id: (await snapshot(phone)).conversations[0].id, text: "after the restore" });
  check("and messages still work", await eventually(async () => (await texts(pc)).includes("after the restore")));
  for (const [app, n] of [[pc, "PC"], [phone, "phone"]]) check(`no page errors on the ${n}`, app.problems.length === 0, app.problems.join(" "));
} finally {
  await pc?.stop(); await phone?.stop();
  forgetBackups();
  resetPhone();
  removeFolders(folders);
}
finish();
