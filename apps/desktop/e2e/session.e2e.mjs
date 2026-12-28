// Replies, "Seen" times, the glitch on new messages, notification privacy, the app lock and the looks
// with their Astra scenes: in the real apps, the PC test build and the phone's test app, over Wi-Fi.
// Usage: node e2e/session.e2e.mjs <test build .exe> <existing temp folder>
import { mkdtempSync } from "node:fs";
import { join } from "node:path";
import { check, finish, removeFolders, resetPhone, sh, sleep, startPhone, startWindows, TEST_APP } from "./devices.mjs";

const [exe, scratch] = process.argv.slice(2);
const [data, webview] = ["data", "webview"].map((name) => mkdtempSync(join(scratch, `session-${name}-`)));
const snapshot = (app) => app.invoke("load");
const eventually = async (test, seconds = 60) => {
  for (let i = 0; i < seconds * 5; i++) { if (await test()) return true; await sleep(200); }
  return false;
};
const contact = async (app) => (await snapshot(app)).conversations[0];
const messages = async (app) => app.invoke("messages", { limit: 100, id: (await contact(app)).id });
const openChat = async (app, name) => {
  await app.click("Messages");
  await app.js(`document.querySelector(".chat .back")?.click()`);
  await sleep(400);
  await app.js(`[...document.querySelectorAll(".conversations li button")].find((b) => b.textContent.includes(${JSON.stringify(name)})).click()`);
  await sleep(800);
};
/** The title and text of each notification in the shade, read from the screen. No screenshot: the shade shows other apps' messages too. */
const notifications = () => {
  sh("cmd statusbar expand-notifications");
  sh("sleep 1");
  const ui = sh("uiautomator dump /data/local/tmp/fh-ui.xml >/dev/null 2>&1; cat /data/local/tmp/fh-ui.xml; rm -f /data/local/tmp/fh-ui.xml");
  const texts = [...ui.matchAll(/text="([^"]*)" resource-id="android:id\/(title|text|big_text)"/g)].map(([, text, kind]) => ({ text, kind: kind === "big_text" ? "text" : kind }));
  const pairs = [];
  texts.forEach((item, i) => { if (item.kind === "title" && texts[i + 1]?.kind === "text") pairs.push({ title: item.text, text: texts[i + 1].text }); });
  return pairs;
};
const closeShade = () => sh("cmd statusbar collapse");
const look = async (app, id) => {
  await app.js(`localStorage.setItem("finalhope-theme", "${id}"); document.documentElement.dataset.theme = "${id}"`);
  await sleep(2500);
};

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
  for (const app of [pc, phone]) if (!(await contact(app))) await app.invoke("add_contact", { id: (await snapshot(app)).nearby[0].id });
  check("contacts", await eventually(async () => (await contact(pc))?.relationship === "added" && (await contact(phone))?.relationship === "added"));
  const [toPhone, toPc] = [(await contact(pc)).id, (await contact(phone)).id];

  // A new message glitches for a second on the screen that shows it, and then stops.
  await phone.js("location.reload()");
  await phone.until("Dashboard", 30);
  await openChat(phone, "pc_user");
  await pc.invoke("send_text", { id: toPhone, text: "Hello from the PC" });
  check("the arrival glitches", await eventually(() => phone.js(`document.querySelector(".log li.fresh")?.textContent.includes("Hello from the PC") ?? false`), 30));
  phone.shot("s1-arrival-glitch.png");
  await sleep(1600);
  check("and then stops", (await phone.js(`document.querySelector(".log li.fresh") === null`)) === true);

  // Seen: the phone has the chat open, so the PC learns when.
  check("the PC sees when it was seen", await eventually(async () => Boolean((await messages(pc)).find((m) => m.outgoing)?.seen_at_ms), 60));
  await openChat(pc, "phone_user");
  check("and says so with seconds", await pc.until((text) => /Seen \d{1,2}:\d{2}:\d{2}/.test(text), 15));
  await pc.shot("s2-seen.png");

  // A reply from the phone, answering that message.
  const first = (await messages(phone)).find((m) => !m.outgoing);
  await phone.invoke("send_reply", { id: toPc, text: "Got it", replyTo: first.id });
  check("the reply arrives with its quote", await eventually(async () => (await messages(pc)).some((m) => !m.outgoing && m.reply?.text === "Hello from the PC"), 60));
  check("the PC shows what it answers", await eventually(() => pc.js(`document.querySelector('.quote[aria-label^="Answers you"]') !== null`), 15));
  await pc.shot("s3-reply.png");
  check("the sent reply glitches on the phone too", await eventually(() => phone.js(`[...document.querySelectorAll(".log li.fresh")].some((li) => li.textContent.includes("Got it"))`), 10));

  // Notification privacy: the phone is away from the app.
  for (const [detail, title, text] of [
    ["all", "pc_user", "Secret plans"],
    ["name", "pc_user", "New message"],
    ["none", "FINAL-HOPE", "New message"],
  ]) {
    await phone.invoke("set_notification_detail", { detail });
    sh("input keyevent 3");
    await sleep(1500);
    await pc.invoke("send_text", { id: toPhone, text: "Secret plans" });
    let seen = [];
    const shown = await eventually(() => {
      seen = notifications();
      const found = seen.some((pair) => pair.title === title && pair.text === text);
      if (!found) closeShade();
      return found;
    }, 60);
    // Only our own entry is printed: the shade also holds the phone owner's other messages.
    check(`notifications show ${detail}`, shown, shown ? `${title} / ${text}` : `not among ${seen.length} notifications`);
    closeShade();
    sh(`am start -n ${TEST_APP}/app.finalhope.messenger.MainActivity`);
    await sleep(2000);
  }

  // The app lock, as the phone shows it when the app opens.
  await phone.invoke("set_app_lock", { current: null, pin: "2580" });
  await phone.js("location.reload()");
  check("the lock asks for the PIN", await phone.until("Enter your PIN", 30));
  check("and shows nothing else", (await phone.js(`document.querySelector("nav") === null`)) === true);
  for (const digit of "1111") await phone.tap(`[...document.querySelectorAll(".keypad button")].find((b) => b.textContent === "${digit}")`);
  check("a wrong PIN is refused", await phone.until("That isn't the PIN", 10));
  phone.shot("s5-lock.png");
  for (const digit of "2580") await phone.tap(`[...document.querySelectorAll(".keypad button")].find((b) => b.textContent === "${digit}")`);
  check("the right PIN opens the app", await phone.until("Dashboard", 15));
  await phone.invoke("set_app_lock", { current: "2580", pin: null });

  // The looks and their scenes on the phone.
  await phone.click("Dashboard");
  for (const id of ["glitch", "aqua", "error", "hacker", "signal"]) {
    await look(phone, id);
    const drawn = await phone.js(`document.querySelector(".backdrop")?.dataset.renderer ?? "none"`);
    check(`the ${id} scene is drawn`, drawn === "webgl2", drawn);
    phone.shot(`s6-look-${id}.png`);
  }

  // Scrolling the chat glitches lightly.
  await openChat(phone, "pc_user");
  // Set and read in one step: the glitch lasts only a quarter of a second.
  const during = await phone.js(`(() => { const log = document.querySelector(".log"); log.dispatchEvent(new Event("scroll")); return document.documentElement.dataset.scrolling; })()`);
  // With Android's animations off, the WebView asks for reduced motion and the app leaves the glitch out.
  const calm = await phone.js(`matchMedia("(prefers-reduced-motion: reduce)").matches`);
  check(calm ? "scrolling stays calm with reduced motion" : "scrolling glitches", during === (calm ? undefined : "true"), String(during));
  await sleep(600);
  check("and stops after", (await phone.js(`document.documentElement.dataset.scrolling === undefined`)) === true);

  // The paper clip (1.5.0) replaced the old file chooser button.
  await phone.tap(`document.querySelector("button[aria-label='Attach']")`);
  check("the paper clip offers the gallery and files", await phone.until("Gallery", 10) && (await phone.text()).includes("File"));
  phone.shot("s7-attach.png");
} finally {
  await pc?.stop();
  await phone?.stop();
  removeFolders([data, webview]);
  finish();
}
