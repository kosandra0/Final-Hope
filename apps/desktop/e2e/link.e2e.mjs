// How long two devices take to find each other, again and again.
// Usage: node e2e/link.e2e.mjs <test exe> <scratch folder> wifi|bluetooth [times]
import { mkdtempSync } from "node:fs";
import { join } from "node:path";
import { check, finish, removeFolders, resetPhone, sleep, startPhone, startWindows } from "./devices.mjs";

const [exe, scratch, kind, times = "20"] = process.argv.slice(2);
const command = kind === "bluetooth" ? "set_bluetooth" : "set_lan";
const LIMIT_MS = 60_000;
const [data, webview] = ["data", "webview"].map((name) => mkdtempSync(join(scratch, `link-${name}-`)));
const linked = async (app) => (await app.invoke("load")).nearby.length === 1;

resetPhone();
let pc, phone;
try {
  [pc, phone] = [await startWindows(exe, data, webview, scratch), await startPhone(scratch)];
  for (const [app, name] of [[pc, "pc_user"], [phone, "phone_user"]]) {
    await app.until("Choose a username");
    await app.invoke("create_profile", { username: name });
  }
  const took = [];
  for (let i = 0; i < Number(times); i++) {
    // Who starts first takes turns, with a gap that differs each time.
    const order = i % 2 ? [pc, phone] : [phone, pc];
    const began = Date.now();
    await order[0].invoke(command, { enabled: true });
    await sleep((i % 5) * 700);
    await order[1].invoke(command, { enabled: true });
    let ok = false;
    while (!ok && Date.now() - began < LIMIT_MS) {
      ok = (await linked(pc)) && (await linked(phone));
      if (!ok) await sleep(100);
    }
    took.push(ok ? Date.now() - began : Infinity);
    for (const app of order) await app.invoke(command, { enabled: false });
    await sleep(800);
  }
  console.log("ms:", took.join(" "));
  check("they always find each other", took.every(Number.isFinite), `slowest ${Math.max(...took)} ms`);
} finally {
  await pc?.stop(); await phone?.stop();
  resetPhone();
  removeFolders([data, webview]);
}
finish();
