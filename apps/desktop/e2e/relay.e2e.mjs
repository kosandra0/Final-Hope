// Three devices: the phone carries messages between the Windows app and a third
// device (lan_peer, also on this computer) that are not connected to each other.
// Usage: node e2e/relay.e2e.mjs <test build .exe> <lan_peer.exe> <existing temp folder>
import { spawn } from "node:child_process";
import { mkdtempSync } from "node:fs";
import { join } from "node:path";
import { check, finish, resetPhone, sleep, startPhone, startWindows, removeFolders } from "./devices.mjs";

const [exe, peerExe, scratch] = process.argv.slice(2);
const [data, webview, third] = ["data", "webview", "third"].map((name) => mkdtempSync(join(scratch, `relay-${name}-`)));
const startPc = () => startWindows(exe, data, webview, scratch);
const snapshot = (app) => app.invoke("load");
const contact = async (app, name) => (await snapshot(app)).conversations.find((c) => c.username === name);
const messages = async (app, name) => app.invoke("messages", { limit: 500, id: (await contact(app, name)).id });
const names = async (app) => (await snapshot(app)).nearby.map((n) => n.username).sort().join();
const eventually = async (test, seconds = 40) => {
  for (let i = 0; i < seconds * 5; i++) { if (await test()) return true; await sleep(200); }
  return false;
};
/** The third device answers every message with "echo: ...". */
const startThird = async (listen) => {
  const child = spawn(peerExe, [third, "third_user", listen], { env: { ...process.env, FINALHOPE_RELAY: "1" } });
  let output = "";
  child.stdout.on("data", (d) => { output += d; });
  child.stderr.on("data", (d) => console.log("third stderr:", String(d).slice(0, 300)));
  await eventually(() => output.includes("READY"));
  const stop = () => new Promise((r) => { if (child.exitCode !== null || child.signalCode !== null) return r(); child.on("exit", r); child.kill(); });
  return { stop, port: output.match(/HERE (\d+)/)?.[1] };
};
const has = (app, text) => async () => (await messages(app, "third_user")).some((m) => m.text === text);
const state = async (app, text) => (await messages(app, "third_user")).find((m) => m.text === text)?.state;

resetPhone();
let pc, phone, peer;
try {
  [pc, phone] = [await startPc(), await startPhone(scratch)];
  for (const [app, name] of [[pc, "pc_user"], [phone, "phone_user"]]) {
    await app.until("Choose a username");
    await app.invoke("create_profile", { username: name });
    check("carrying starts off", (await snapshot(app)).relay === false);
    await app.invoke("set_relay", { enabled: true });
  }
  // The PC and the third device meet once. After that they are never connected again.
  peer = await startThird("here");
  await pc.invoke("set_lan", { enabled: true });
  await pc.invoke("connect_to", { address: `127.0.0.1:${peer.port}` });
  check("the PC meets the third device", await eventually(async () => (await names(pc)) === "third_user"));
  await pc.invoke("add_contact", { id: (await snapshot(pc)).nearby[0].id });
  await sleep(1000);
  await peer.stop();
  peer = await startThird("no");
  await phone.invoke("set_lan", { enabled: true });
  check("the phone is connected to both", await eventually(async () => (await names(phone)) === "pc_user,third_user"));
  check("the PC only to the phone", (await names(pc)) === "phone_user", await names(pc));
  for (const person of (await snapshot(phone)).nearby) await phone.invoke("add_contact", { id: person.id });
  await pc.invoke("add_contact", { id: (await snapshot(pc)).nearby[0].id });
  await sleep(1000);

  const id = (await contact(pc, "third_user")).id;
  let began = Date.now();
  await pc.invoke("send_text", { id, text: "through the phone" });
  check("a message and its answer pass through the phone", await eventually(has(pc, "echo: through the phone")), `${Date.now() - began} ms`);
  check("the message is delivered", await eventually(async () => (await state(pc, "through the phone")) === "delivered"));
  check("the phone shows no text of theirs", (await snapshot(phone)).conversations.every((c) => c.last_text === null));

  began = Date.now();
  for (let n = 0; n < 20; n++) await pc.invoke("send_text", { id, text: `n${n}` });
  check("20 messages and 20 answers", await eventually(async () => (await messages(pc, "third_user")).filter((m) => m.text.startsWith("echo: n")).length === 20), `${Date.now() - began} ms`);
  check("nothing is left on the phone", await eventually(async () => (await snapshot(phone)).carried === 0));

  // Stopping it before its last receipt is confirmed would, rightly, repeat that receipt.
  await sleep(2000);
  check("and it stays that way", (await snapshot(phone)).carried === 0);
  await peer.stop();
  check("the third device is gone", await eventually(async () => (await names(phone)) === "pc_user", 60));
  await pc.invoke("send_text", { id, text: "kept by the phone" });
  check("the PC says a contact carries it", await eventually(async () => (await state(pc, "kept by the phone")) === "relayed"));
  check("the phone keeps it", (await snapshot(phone)).carried === 1);
  await phone.press("Settings");
  check("and says so", await phone.until("Messages waiting here for others: 1"));
  phone.shot("r1-carrying.png");
  await pc.click("Messages");
  await pc.js(`[...document.querySelectorAll(".conversations button")].find((b) => b.textContent.includes("third_user")).click()`);
  check("the PC shows it honestly", await pc.until("Carried by a contact, not delivered yet"));
  await pc.shot("r2-relayed.png");
  await pc.stop();
  await phone.stop();
  phone = await startPhone(scratch);
  peer = await startThird("no");
  check("with the PC off, the phone hands it over and takes the answer", await eventually(async () => (await names(phone)) === "third_user" && (await snapshot(phone)).carried === 2, 60), `${(await snapshot(phone)).carried}`);
  await peer.stop();
  await eventually(async () => (await names(phone)) === "", 60);
  pc = await startPc();
  check("with the third device off, the PC gets the answer", await eventually(has(pc, "echo: kept by the phone"), 60));
  check("and the proof of delivery", await eventually(async () => (await state(pc, "kept by the phone")) === "delivered"));
  const texts = (await messages(pc, "third_user")).map((m) => m.text);
  check("nothing is shown twice", new Set(texts).size === texts.length && texts.length === 44, `${texts.length}`);
  for (const [app, name] of [[pc, "PC"], [phone, "phone"]]) check(`no page errors on the ${name}`, app.problems.length === 0, app.problems.join(" "));
} finally {
  await pc?.stop(); await phone?.stop(); await peer?.stop();
  resetPhone();
  removeFolders([data, webview, third]);
}
finish();
