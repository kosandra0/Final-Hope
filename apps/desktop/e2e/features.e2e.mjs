// Pictures, search, muting, deleting one message, voice notes, the files list, groups with files: in the real apps.
// The voice note records two seconds with the phone's microphone. It stays in the test apps, which are emptied at the end.
// Usage: node e2e/features.e2e.mjs <test build .exe> <existing temp folder> <wifi|internet|bluetooth>
import { mkdtempSync } from "node:fs";
import { join } from "node:path";
import { check, finish, removeFolders, resetPhone, sh, sleep, startPhone, startWindows, TEST_APP } from "./devices.mjs";

const [exe, scratch, kind = "internet"] = process.argv.slice(2);
const [data, webview] = ["data", "webview"].map((name) => mkdtempSync(join(scratch, `features-${name}-`)));
const snapshot = (app) => app.invoke("load");
const eventually = async (test, seconds = 60) => {
  for (let i = 0; i < seconds * 5; i++) { if (await test()) return true; await sleep(200); }
  return false;
};
const contact = async (app) => (await snapshot(app)).conversations[0];
const messages = async (app) => app.invoke("messages", { limit: 100, id: (await contact(app)).id });
const lastFile = async (app) => (await messages(app)).filter((m) => m.file).at(-1);
const openChat = async (app, name) => {
  await app.click("Messages");
  await app.js(`document.querySelector(".chat .back")?.click()`);
  await sleep(400);
  await app.js(`[...document.querySelectorAll(".conversations li button")].find((b) => b.textContent.includes(${JSON.stringify(name)})).click()`);
  await sleep(500);
};
/** A small real picture, drawn by the page itself, and sent the way the file form does it. */
const sendPicture = (app, id, name) => app.js(`(async () => {
  const canvas = Object.assign(document.createElement("canvas"), { width: 320, height: 200 });
  const paint = canvas.getContext("2d");
  paint.fillStyle = "#3ddc84"; paint.fillRect(0, 0, 320, 200); paint.fillStyle = "#04150e"; paint.font = "40px monospace"; paint.fillText("picture", 70, 110);
  const bytes = new Uint8Array(await (await new Promise((r) => canvas.toBlob(r, "image/png"))).arrayBuffer());
  const call = window.__TAURI_INTERNALS__.invoke;
  const token = await call("begin_file", { id: ${JSON.stringify(id)}, name: ${JSON.stringify(name)}, size: bytes.length });
  await call("add_file_part", { token, part: btoa(String.fromCharCode(...bytes)) });
  await call("finish_file", { token });
  return "SENT";
})()`);

resetPhone();
let pc, phone;
try {
  [pc, phone] = [await startWindows(exe, data, webview, scratch), await startPhone(scratch)];
  for (const [app, name] of [[pc, "pc_user"], [phone, "phone_user"]]) {
    await app.until("Choose a username");
    await app.invoke("create_profile", { username: name });
  }
  const command = { wifi: "set_lan", internet: "set_internet", bluetooth: "set_bluetooth" }[kind];
  for (const app of [pc, phone]) await app.invoke(command, { enabled: true });
  if (kind === "internet") {
    const codes = [(await snapshot(pc)).code, (await snapshot(phone)).code];
    await pc.invoke("add_by_code", { code: codes[1] });
    await phone.invoke("add_by_code", { code: codes[0] });
  }
  check("linked", await eventually(async () => (await snapshot(pc)).nearby.length === 1 && (await snapshot(phone)).nearby.length === 1, 120));
  for (const app of [pc, phone]) if (!(await contact(app))) await app.invoke("add_contact", { id: (await snapshot(app)).nearby[0].id });
  check("contacts", await eventually(async () => (await contact(pc))?.relationship === "added" && (await contact(phone))?.relationship === "added"));
  const [toPhone, toPc] = [(await contact(pc)).id, (await contact(phone)).id];

  // A picture is shown only after a tap.
  check("a picture is offered", (await sendPicture(pc, toPhone, "green.png")) === "SENT");
  await openChat(phone, "pc_user");
  check("the phone is asked", await phone.until("Wants to send you this file"));
  await phone.press("Accept file");
  check("the picture arrives", await eventually(async () => (await lastFile(phone))?.file.state === "received", 120), `${(await lastFile(phone))?.file.state}`);
  check("it is not opened by itself", (await phone.js(`document.querySelector("img.picture") === null`)) === true);
  await phone.press("Show picture");
  check("a tap shows it", await eventually(() => phone.js(`document.querySelector("img.picture")?.naturalWidth === 320`), 15));
  phone.shot("n1-picture.png");

  // A voice note, recorded on the phone.
  await phone.press("Voice note");
  await phone.press("Start recording");
  for (let i = 0; i < 12; i++) {
    const ui = sh("uiautomator dump /data/local/tmp/fh-ui.xml >/dev/null 2>&1; cat /data/local/tmp/fh-ui.xml; rm -f /data/local/tmp/fh-ui.xml");
    const at = /record audio/i.test(ui) && ui.match(/text="(?:Allow|While using the app|Allow only while using the app)"[^>]*?bounds="\[(\d+),(\d+)\]\[(\d+),(\d+)\]"/i);
    if (at) {
      phone.shot("n2-microphone.png");
      const [x1, y1, x2, y2] = at.slice(1).map(Number);
      sh(`input tap ${(x1 + x2) >> 1} ${(y1 + y2) >> 1}`);
      break;
    }
    if ((await phone.text()).includes("Recording 0:")) break;
    await sleep(400);
  }
  check("the phone records", await phone.until("Recording 0:0", 15), (await phone.text()).match(/microphone[^.]*\./)?.[0] ?? "");
  await sleep(2500);
  await phone.press("Stop recording");
  check("it can be heard before sending", await phone.until("Listen before you send it"));
  await phone.press("Send voice note");
  check("the voice note is offered", await eventually(async () => /Voice note .*\.webm/.test((await lastFile(pc))?.text ?? ""), 60));
  await openChat(pc, "phone_user");
  await pc.until("Accept file");
  await pc.click("Accept file");
  check("the voice note arrives", await eventually(async () => (await lastFile(pc))?.file.state === "received", 120), `${(await lastFile(pc))?.file.size} bytes`);
  await pc.click("Listen");
  const playable = await eventually(() => pc.js(`document.querySelector("audio.sound")?.readyState >= 1`), 15);
  check("the PC can play it", playable, playable ? "" : await pc.js(`JSON.stringify({ audio: Boolean(document.querySelector("audio.sound")), error: document.querySelector("audio.sound")?.error?.code, buttons: [...document.querySelectorAll(".log button")].map((b) => b.textContent), alerts: [...document.querySelectorAll(".log [role=alert]")].map((a) => a.textContent), canPlay: document.createElement("audio").canPlayType("audio/webm;codecs=opus") })`));
  await pc.shot("n3-voice.png");

  // Search, with the result opened in its conversation.
  for (const text of ["The water is at the school", "Bring batteries"]) await pc.invoke("send_text", { id: toPhone, text });
  check("texts arrive", await eventually(async () => (await messages(phone)).some((m) => m.text === "Bring batteries")));
  await phone.js(`document.querySelector(".chat .back")?.click()`);
  await sleep(500);
  await phone.fill("input[type=search]", "WATER");
  check("the search finds the message", await phone.until("The water is at the school") && await phone.js(`document.querySelector("mark")?.textContent === "water"`));
  phone.shot("n4-search.png");
  await phone.js(`document.querySelector(".conversations time").closest("button").click()`);
  check("and opens it", await eventually(() => phone.js(`document.querySelector("li.found")?.textContent.includes("water")`), 10));

  // Muting, and deleting one message on one device only.
  await phone.click("Verify, mute, block or delete");
  await phone.click("Mute notifications");
  check("muted", await eventually(async () => (await contact(phone)).muted === true, 10));
  await phone.js(`[...document.querySelectorAll(".bubble")].find((b) => b.textContent.includes("batteries")).click()`);
  await phone.until("Delete from this device");
  await phone.click("Delete from this device");
  check("one message is deleted here", await eventually(async () => !(await messages(phone)).some((m) => m.text === "Bring batteries"), 10));
  check("and the other device keeps it", (await messages(pc)).some((m) => m.text === "Bring batteries"));

  // All files, and old messages.
  const list = await phone.invoke("files");
  check("both files are in the list", list.files?.length === 2, JSON.stringify(list).slice(0, 90));
  await phone.js(`document.querySelector(".chat .back")?.click()`);
  await sleep(400);
  await phone.js(`(() => { const i = document.querySelector("input[type=search]"); i.focus(); i.select(); })()`);
  await phone.js(`document.execCommand("delete")`);
  await phone.until("All files");
  await phone.click("All files");
  check("the files screen shows them", await phone.until("green.png"));
  phone.shot("n5-files.png");
  check("messages can be kept for 30 days", (await phone.invoke("set_keep_days", { days: 30 })).keep_days === 30 && (await messages(phone)).length > 0);

  // A group with a file and typing.
  const group = await pc.invoke("create_group", { name: "Street 5", people: [toPhone] });
  check("the phone is invited", await eventually(async () => (await snapshot(phone)).groups[0]?.status === "invited"));
  await phone.invoke("answer_group", { group, join: true });
  check("both are in the group", await eventually(async () => (await snapshot(pc)).groups[0].members.filter((m) => m.joined).length === 2));
  check("a picture is offered to the group", (await sendPicture(pc, group, "group.png")) === "SENT");
  const inGroup = async () => (await phone.invoke("group_messages", { group, limit: 20 })).find((m) => m.file);
  check("the phone gets the offer", await eventually(async () => Boolean(await inGroup())));
  const offer = await inGroup();
  await phone.invoke("answer_file", { id: toPc, message: offer.id, outgoing: false, answer: "accept" });
  check("the group's picture arrives", await eventually(async () => (await inGroup()).file.state === "received", 120), (await inGroup()).file.state);
  await pc.invoke("typing", { id: group, now: true });
  check("typing in the group is seen", await eventually(async () => (await snapshot(phone)).nearby.some((n) => n.typing_in === group), 10));
  for (const [app, name] of [[pc, "PC"], [phone, "phone"]]) check(`no page errors on the ${name}`, app.problems.length === 0, app.problems.join(" "));
} finally {
  await pc?.stop(); await phone?.stop();
  resetPhone();
  removeFolders([data, webview]);
}
finish();
