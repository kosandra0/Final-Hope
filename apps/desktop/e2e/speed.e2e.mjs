// How fast a file moves over Bluetooth.
// Usage: node e2e/speed.e2e.mjs <test exe> <scratch folder> [bytes]
import { randomBytes } from "node:crypto";
import { mkdtempSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { check, finish, removeFolders, resetPhone, sleep, startPhone, startWindows } from "./devices.mjs";

const [exe, scratch, size = "60000"] = process.argv.slice(2);
const bytes = Number(size);
const [data, webview, files] = ["data", "webview", "files"].map((name) => mkdtempSync(join(scratch, `speed-${name}-`)));
const load = (app) => app.invoke("load");
const eventually = async (test, seconds) => {
  for (const end = Date.now() + seconds * 1000; Date.now() < end;) { if (await test()) return true; await sleep(100); }
  return false;
};
const last = async (app) => (await app.invoke("messages", { limit: 500, id: (await load(app)).conversations[0].id })).filter((m) => m.file).at(-1);

resetPhone();
let pc, phone;
try {
  [pc, phone] = [await startWindows(exe, data, webview, scratch), await startPhone(scratch)];
  for (const [app, name] of [[pc, "pc_user"], [phone, "phone_user"]]) { await app.until("Choose a username"); await app.invoke("create_profile", { username: name }); }
  for (const app of [phone, pc]) await app.invoke("set_bluetooth", { enabled: true });
  check("linked", await eventually(async () => (await load(pc)).nearby.length === 1 && (await load(phone)).nearby.length === 1, 120));
  for (const [app, name] of [[phone, "pc_user"], [pc, "phone_user"]]) { await app.until(`Add ${name}`); await app.click(`Add ${name}`); await sleep(1500); }
  const path = join(files, "speed.bin");
  writeFileSync(path, randomBytes(bytes));
  await pc.click("Send a file");
  const { result } = await pc.send("Runtime.evaluate", { expression: `document.querySelector("#file")` });
  await pc.send("DOM.setFileInputFiles", { files: [path], objectId: result.objectId });
  await pc.until("Send speed.bin"); await pc.click("Send file");
  await phone.until("Wants to send you this file", 60); await phone.press("Accept file");
  const began = Date.now();
  const ok = await eventually(async () => (await last(phone)).file.state === "received", 240);
  check("PC to phone", ok, `${(bytes / (Date.now() - began)).toFixed(1)} KB/s`);

  // The other way. The phone's own file window can't be used here, so the page gets the file directly.
  const id = (await load(phone)).conversations[0].id;
  const token = await phone.invoke("begin_file", { id, name: "back.bin", size: bytes });
  for (let at = 0; at < bytes; at += 32768) await phone.invoke("add_file_part", { token, part: randomBytes(Math.min(32768, bytes - at)).toString("base64") });
  await phone.invoke("finish_file", { token });
  check("the PC is asked", await eventually(async () => (await last(pc)).text === "back.bin", 60));
  await pc.invoke("answer_file", { id: (await load(pc)).conversations[0].id, message: (await last(pc)).id, outgoing: false, answer: "accept" });
  const back = Date.now();
  const arrived = await eventually(async () => (await last(pc)).file.state === "received", 60 + bytes / 1000);
  check("phone to PC", arrived, `${(bytes / (Date.now() - back)).toFixed(1)} KB/s`);
  if (!arrived) console.log("PC to PC state", JSON.stringify(await last(pc)), JSON.stringify((await load(pc)).nearby), "phone", JSON.stringify(await last(phone)), JSON.stringify((await load(phone)).nearby));
} finally {
  await pc?.stop(); await phone?.stop();
  resetPhone();
  removeFolders([data, webview, files]);
}
finish();
