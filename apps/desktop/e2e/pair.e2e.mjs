// The Windows app and the phone app exchange messages over a real connection.
// Usage: node e2e/pair.e2e.mjs <test build .exe> <existing temp folder> <wifi|bluetooth>
import { mkdtempSync } from "node:fs";
import { join } from "node:path";
import { check, finish, resetPhone, sh, sleep, startPhone, startWindows, removeFolders } from "./devices.mjs";

const [exe, scratch, kind] = process.argv.slice(2);
const { label, command, route } = {
  wifi: { label: "local Wi-Fi", command: "set_lan", route: "lan" },
  bluetooth: { label: "Bluetooth", command: "set_bluetooth", route: "bluetooth" },
}[kind];
// Bluetooth is much slower, so it gets fewer messages and more time.
const quick = kind === "wifi" ? 50 : 10;
const patience = kind === "wifi" ? 60 : 120;
const data = mkdtempSync(join(scratch, "pair-"));
const webview = mkdtempSync(join(scratch, "pair-webview-"));
const startPc = () => startWindows(exe, data, webview, scratch);
const snapshot = (app) => app.invoke("load");
const contact = async (app, name) => (await snapshot(app)).conversations.find((c) => c.username === name);
const messages = async (app, name) => app.invoke("messages", { limit: 500, id: (await contact(app, name)).id });
const eventually = async (test, seconds = 20) => {
  for (let i = 0; i < seconds * 5; i++) { if (await test()) return true; await sleep(200); }
  return false;
};
const allDelivered = (app, name) => eventually(async () => (await messages(app, name)).filter((m) => m.outgoing).every((m) => m.state === "delivered"), patience);

resetPhone();
let pc, phone;
try {
  [pc, phone] = [await startPc(), await startPhone(scratch)];
  for (const [app, name] of [[pc, "pc_user"], [phone, "phone_user"]]) {
    await app.until("Choose a username");
    await app.fill("input", name);
    await app.js("document.querySelector('.online input').click()");
    await app.click("Create identity");
    check(`${name} created`, await app.until("Short code"));
  }
  for (const app of [pc, phone]) check("every connection starts off", (await snapshot(app)).lan === "off" && (await snapshot(app)).bluetooth === "off");
  await phone.press(`Turn on ${label}`);
  await pc.click(`Turn on ${label}`);
  let began = Date.now();
  check("the PC finds the phone", await pc.until("Add phone_user", patience), `${Date.now() - began} ms`);
  check("the phone sees the PC", await phone.until("Add pc_user", 10));
  check(`the link uses ${label}`, (await snapshot(pc)).nearby[0]?.route === route && (await snapshot(phone)).nearby[0]?.route === route);
  phone.shot("p1-nearby.png"); await pc.shot("w1-nearby.png");

  await pc.click("Add phone_user");
  await pc.until("Send");
  await pc.fill("textarea", "Hello from the PC 🙂 <b>not bold</b>");
  await pc.enter();
  check("the PC message is delivered", await pc.until("· Delivered"));
  check("the phone shows an unread request", (await contact(phone, "pc_user")).relationship === "request" && (await contact(phone, "pc_user")).unread === 1);
  await phone.press("Messages");
  await phone.tap(`[...document.querySelectorAll(".conversations button")].find((b) => b.textContent.includes("pc_user"))`);
  check("the phone shows the text as plain text", await phone.until("<b>not bold</b>"));
  await phone.press("Accept pc_user");
  await phone.type("Reply%sfrom%sthe%sphone", "textarea");
  phone.shot("p2-typing.png");
  check("the message box is visible above the keyboard", await phone.js(`(()=>{const r=document.querySelector("textarea").getBoundingClientRect();return r.top>=0&&r.bottom<=innerHeight})()`));
  await phone.press("Send");
  check("the reply arrives on the PC", await pc.until("Reply from the phone"));
  // Each sees that the other is typing, and that it ends without any message.
  const gone = (app, text) => eventually(() => app.js(`!document.body.innerText.includes(${JSON.stringify(text)})`), 15);
  await pc.fill("textarea", "not sent");
  began = Date.now();
  check("the phone shows that the PC is typing", await phone.until("pc_user is typing", 10), `${Date.now() - began} ms`);
  phone.shot("p3-typing.png");
  check("it ends by itself", await gone(phone, "is typing"), `${Date.now() - began} ms`);
  await pc.fill("textarea", "");
  await phone.type("abc", "textarea");
  check("the PC shows that the phone is typing", await pc.until("phone_user is typing", 10));
  await pc.shot("w3-typing.png");
  sh("input keyevent 67 67 67");
  check("and that it stopped", await gone(pc, "is typing"));
  check("the reply is confirmed on the phone", await phone.until("· Delivered"));
  await phone.hideKeyboard();
  phone.shot("p3-chat.png"); await pc.shot("w2-chat.png");
  check("both show the same safety number", (await contact(pc, "phone_user")).safety_number === (await contact(phone, "pc_user")).safety_number);

  await phone.stop();
  check("the PC notices the phone is gone", await pc.until("Not connected", 60));
  await pc.fill("textarea", "Sent while the phone was off");
  await pc.enter();
  check("an unsent message says so", await pc.until("Waiting to connect") || await pc.until("Will try again", 1));
  await pc.stop();
  pc = await startPc();
  phone = await startPhone(scratch);
  began = Date.now();
  check("after both restart, the waiting message is delivered", await eventually(async () => (await contact(phone, "pc_user")) && (await messages(phone, "pc_user")).some((m) => m.text === "Sent while the phone was off"), patience), `${Date.now() - began} ms`);
  check("and confirmed", await allDelivered(pc, "phone_user"));

  const ids = [(await contact(pc, "phone_user")).id, (await contact(phone, "pc_user")).id];
  began = Date.now();
  for (let n = 0; n < quick; n++) {
    await pc.invoke("send_text", { id: ids[0], text: `pc ${n}` });
    await phone.invoke("send_text", { id: ids[1], text: `phone ${n}` });
  }
  check(`${2 * quick} quick messages are all confirmed`, (await allDelivered(pc, "phone_user")) && (await allDelivered(phone, "pc_user")), `${Date.now() - began} ms`);
  for (const [app, name, prefix] of [[pc, "phone_user", "phone"], [phone, "pc_user", "pc"]]) {
    const got = (await messages(app, name)).filter((m) => !m.outgoing).map((m) => m.text).filter((t) => /^\w+ \d+$/.test(t));
    check(`${name}'s messages arrived once each, in order`, JSON.stringify(got) === JSON.stringify(Array.from({ length: quick }, (_, n) => `${prefix} ${n}`)), `${got.length}`);
  }

  sh("input keyevent 3");
  await sleep(3000);
  await phone.close();
  phone = await startPhone(scratch);
  check("after using another app, the phone connects again", await eventually(async () => (await snapshot(phone)).nearby.some((peer) => peer.username === "pc_user"), patience));

  await phone.invoke("block_contact", { id: ids[1] });
  await pc.invoke("send_text", { id: ids[0], text: "blocked?" });
  await sleep(5000);
  check("a blocked sender gets nothing through", !(await messages(phone, "pc_user")).some((m) => m.text === "blocked?") && (await messages(pc, "phone_user")).at(-1).state !== "delivered");
  check(`turning ${label} off ends the connection`, (await pc.invoke(command, { enabled: false }))[kind === "wifi" ? "lan" : "bluetooth"] === "off" && await eventually(async () => !(await snapshot(pc)).nearby.some((peer) => peer.username === "phone_user")));
  for (const [app, name] of [[pc, "PC"], [phone, "phone"]]) check(`no page errors on the ${name}`, app.problems.length === 0, app.problems.join(" "));
} finally {
  await pc?.stop(); await phone?.stop();
  resetPhone();
  removeFolders([data, webview]);
}
finish();
