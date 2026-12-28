// 1.5.0 on the real devices, linked over the internet like the owner's two phones:
// the composer (microphone ↔ Send, paper clip), holding and locking a voice note with real touches,
// automatic download, the speed of a larger file, a person's info, and the themed lock screen.
// Usage: node e2e/v150.e2e.mjs <test build .exe> <existing temp folder>
import { randomBytes } from "node:crypto";
import { mkdtempSync } from "node:fs";
import { join } from "node:path";
import { check, finish, removeFolders, resetPhone, sh, sleep, startPhone, startWindows, TEST_APP } from "./devices.mjs";

const [exe, scratch] = process.argv.slice(2);
const [data, webview] = ["data", "webview"].map((name) => mkdtempSync(join(scratch, `v150-${name}-`)));
const load = (app) => app.invoke("load");
const eventually = async (test, seconds = 60) => {
  for (const end = Date.now() + seconds * 1000; Date.now() < end;) { if (await test()) return true; await sleep(200); }
  return false;
};
const contact = async (app) => (await load(app)).conversations[0];
const files = async (app) => (await app.invoke("messages", { limit: 500, id: (await contact(app)).id })).filter((m) => m.file);
const lastFile = async (app) => (await files(app)).at(-1);
const has = (app, selector) => app.js(`!!document.querySelector(${JSON.stringify(selector)})`);

/** Offers bytes the way the page does after a file is chosen. */
async function offer(app, name, bytes) {
  const token = await app.invoke("begin_file", { id: (await contact(app)).id, name, size: bytes.length });
  for (let at = 0; at < bytes.length; at += 1 << 20) {
    await app.invoke("add_file_part", { token, part: bytes.subarray(at, at + (1 << 20)).toString("base64") });
  }
  return app.invoke("finish_file", { token });
}

const hold = (phone, selector, ms, moves) => phone.hold(`document.querySelector(${JSON.stringify(selector)})`, ms, moves);

resetPhone();
let pc, phone;
try {
  [pc, phone] = [await startWindows(exe, data, webview, scratch), await startPhone(scratch)];
  sh(`pm grant ${TEST_APP} android.permission.RECORD_AUDIO`);
  for (const [app, name] of [[pc, "pc_user"], [phone, "phone_user"]]) {
    await app.until("Choose a username");
    await app.fill("input", name);
    await app.click("Create identity");
    check(`${name}: the internet comes on`, await eventually(async () => (await load(app)).internet === "on", 40));
  }
  const [pcCode, phoneCode] = [(await load(pc)).code, (await load(phone)).code];
  await pc.invoke("add_by_code", { code: phoneCode });
  await phone.invoke("add_by_code", { code: pcCode });
  check("they become contacts", await eventually(async () => (await contact(pc))?.relationship === "added" && (await contact(phone))?.relationship === "added", 90));
  check("linked over the internet", await eventually(async () => (await load(pc)).nearby.some((p) => p.route === "internet") && (await load(phone)).nearby.some((p) => p.route === "internet"), 120));

  // The phone's chat: microphone first, Send while there is text.
  await phone.press("Messages");
  await phone.tap(`[...document.querySelectorAll("li button")].find(b=>b.textContent.startsWith("pc_user"))`);
  check("phone: the chat opened", await eventually(() => has(phone, ".chat textarea"), 10));
  check("phone: a microphone, not Send, while the box is empty", (await has(phone, "button[aria-label='Record a voice note']")) && !(await has(phone, "button[aria-label='Send']")));
  await phone.type("hello", "textarea");
  check("phone: typing turns it into Send", await eventually(() => has(phone, "button[aria-label='Send']"), 5));
  await phone.shot("v-p1-typing.png");
  await phone.tap(`document.querySelector("button[aria-label='Send']")`);
  check("phone: the text is sent and the microphone is back", await eventually(async () => (await has(phone, "button[aria-label='Record a voice note']")) && (await pc.invoke("messages", { limit: 50, id: (await contact(pc)).id })).some((m) => m.text === "hello"), 30));
  await phone.hideKeyboard();

  // The paper clip.
  await phone.tap(`document.querySelector("button[aria-label='Attach']")`);
  const items = await phone.js(`[...document.querySelectorAll("[role=menuitem]")].map(b=>b.textContent).join(",")`);
  check("phone: the paper clip offers Gallery, File and Place", items === "Gallery,File,Place", items);
  await phone.shot("v-p2-attach.png");
  await phone.tap(`document.querySelector("button[aria-label='Attach']")`);
  check("phone: tapping it again closes the menu", !(await has(phone, "[role=menu]")));

  // The first press asks in the app's own window; "Allow microphone" starts a locked
  // recording, which is thrown away here.
  await phone.tap(`document.querySelector("button[aria-label='Record a voice note']")`);
  check("phone: the app asks for the microphone itself", await eventually(() => has(phone, "[role=dialog][aria-label='Microphone']"), 5));
  await phone.shot("v-p2-permit.png");
  await phone.click("Allow microphone");
  check("phone: allowing starts a recording", await eventually(() => has(phone, "button[aria-label='Delete recording']"), 15));
  await phone.tap(`document.querySelector("button[aria-label='Delete recording']")`);
  await eventually(() => has(phone, "button[aria-label='Record a voice note']"), 10);

  // A short tap only explains.
  await hold(phone, "button[aria-label='Record a voice note']", 80);
  check("phone: a short tap explains how to record", await phone.until("Hold to record, let go to send", 3));
  check("phone: and sends nothing", (await files(pc)).length === 0);

  // Held for two seconds and let go: sent, and the PC gets it without a tap.
  let began = Date.now();
  await hold(phone, "button[aria-label='Record a voice note']", 2000);
  check("PC: the held voice note arrives by itself", await eventually(async () => (await lastFile(pc))?.file.state === "received", 60), `${Date.now() - began} ms, ${(await lastFile(pc))?.text}`);

  // Slid up: locked, so it keeps recording after the finger is lifted.
  await hold(phone, "button[aria-label='Record a voice note']", 300, [[0, -40], [0, -90], [0, -120]]);
  check("phone: sliding up locks the recording", await eventually(() => has(phone, "button[aria-label='Send voice note']"), 5));
  await sleep(1500);
  await phone.shot("v-p3-locked.png");
  await phone.tap(`document.querySelector("button[aria-label='Send voice note']")`);
  check("PC: the locked voice note arrives too", await eventually(async () => (await files(pc)).filter((m) => m.file.state === "received").length === 2, 60));

  // Slid left: thrown away.
  await hold(phone, "button[aria-label='Record a voice note']", 300, [[-60, 0], [-130, 0], [-160, 0]]);
  await sleep(2000);
  check("phone: sliding left throws it away", (await files(pc)).length === 2 && (await has(phone, "button[aria-label='Record a voice note']")));

  // Speed: a 3.7 MB picture like the owner's, PC to phone, with no tap; then 8 MB that needs one.
  const png = Buffer.concat([Buffer.from("89504e470d0a1a0a0000000d49484452", "hex"), randomBytes(3_700_000)]);
  began = Date.now();
  await offer(pc, "shot.png", png);
  const pictureOk = await eventually(async () => (await lastFile(phone))?.text === "shot.png" && (await lastFile(phone)).file.state === "received", 240);
  const pictureMs = Date.now() - began;
  check("phone: a 3.7 MB picture arrives by itself", pictureOk, `${pictureMs} ms, ${(png.length / pictureMs).toFixed(0)} KB/s`);
  const big = randomBytes(8_000_000);
  await offer(pc, "big.bin", big);
  check("phone: a large other file still asks first", await eventually(async () => (await lastFile(phone))?.text === "big.bin" && (await lastFile(phone)).file.state === "offered", 60));
  const offered = await lastFile(phone);
  began = Date.now();
  await phone.invoke("answer_file", { id: (await contact(phone)).id, message: offered.id, outgoing: false, answer: "accept" });
  const bigOk = await eventually(async () => (await lastFile(phone)).file.state === "received", 400);
  const bigMs = Date.now() - began;
  check("phone: 8 MB after accepting", bigOk, `${bigMs} ms, ${(big.length / bigMs).toFixed(0)} KB/s`);

  // Who they are: tap the name.
  await phone.tap(`document.querySelector(".chat header .who-name")`);
  check("phone: the name opens their info", await phone.until("Voice notes sent", 5));
  const stats = await phone.js(`Object.fromEntries([...document.querySelectorAll(".stat")].map(s=>[s.querySelector("dt").textContent,s.querySelector("dd").textContent]))`);
  check("phone: counts", stats["Messages sent"] === "1" && stats["Voice notes sent"] === "2" && stats["Files received"] === "2", JSON.stringify(stats));
  check("phone: connected now", await phone.until("Connected now over the internet", 3));
  await phone.shot("v-p4-profile.png");
  await phone.tap(`[...document.querySelectorAll(".sheet button")].find(b=>b.textContent==="Close")`);
  check("phone: Close closes it", !(await has(phone, ".sheet")));

  // The PC side of the same.
  await pc.click("Messages");
  await pc.js(`[...document.querySelectorAll("button")].find(b=>b.textContent.includes("phone_user")).click()`);
  await pc.until("phone_user");
  await pc.shot("v-w1-chat.png");
  await pc.js(`document.querySelector(".chat header .who-name").click()`);
  check("PC: the name opens their info", await pc.until("Voice notes received", 5));
  await sleep(600);
  await pc.shot("v-w2-profile.png");

  // The themed lock screen, opened and unlocked with real taps.
  await phone.invoke("set_app_lock", { current: null, pin: "2580" });
  await phone.js("location.reload()");
  check("phone: the lock screen asks for the PIN", await phone.until("Enter your PIN", 15));
  check("phone: with the look's backdrop", await has(phone, ".lock canvas"));
  await sleep(1200);
  await phone.shot("v-p5-lock.png");
  for (const key of "1111") await phone.press(key);
  check("phone: a wrong PIN is refused", await phone.until("isn't the PIN", 5));
  await sleep(300);
  await phone.shot("v-p6-denied.png");
  for (const key of "2580") await phone.press(key);
  check("phone: the right PIN opens the app", await eventually(async () => !(await has(phone, ".lock")), 10));

  check("no page problems on the PC", pc.problems.length === 0, pc.problems.join(" | "));
  check("no page problems on the phone", phone.problems.length === 0, phone.problems.join(" | "));
} finally {
  await pc?.stop(); await phone?.stop();
  resetPhone();
  removeFolders([data, webview]);
}
finish();
