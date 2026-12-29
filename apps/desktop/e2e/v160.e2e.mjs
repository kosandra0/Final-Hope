// 1.6.0 event motions on the real devices, linked over the internet: the launch motion, the motion
// beside a message on its way, Access Granted when a contact is verified, and Connection Lost when
// the other device goes away.
// Usage: node e2e/v160.e2e.mjs <test build .exe> <existing temp folder>
import { mkdtempSync } from "node:fs";
import { join } from "node:path";
import { check, finish, removeFolders, resetPhone, sleep, startPhone, startWindows } from "./devices.mjs";

const [exe, scratch] = process.argv.slice(2);
const [data, webview] = ["data", "webview"].map((name) => mkdtempSync(join(scratch, `v160-${name}-`)));
const load = (app) => app.invoke("load");
const eventually = async (test, seconds = 60) => {
  for (const end = Date.now() + seconds * 1000; Date.now() < end;) { if (await test()) return true; await sleep(150); }
  return false;
};
const contact = async (app) => (await load(app)).conversations[0];
const has = (app, selector) => app.js(`!!document.querySelector(${JSON.stringify(selector)})`);
/** Whether a canvas has drawn something (not all clear). */
const drawn = (app, selector) => app.js(`(() => { const c = document.querySelector(${JSON.stringify(selector)}); if (!c || !c.width) return false;
  const d = c.getContext("2d").getImageData(0, 0, c.width, c.height).data; for (let i = 3; i < d.length; i += 4) if (d[i]) return true; return false; })()`);

resetPhone();
let pc, phone;
try {
  [pc, phone] = [await startWindows(exe, data, webview, scratch), await startPhone(scratch)];
  for (const [app, name] of [[pc, "pc_user"], [phone, "phone_user"]]) {
    await app.until("Choose a username");
    await app.fill("input", name);
    await app.click("Create identity");
    // It lasts 1.6 s, often less than a slow phone takes to answer, so its mark in sessionStorage counts too.
    const seen = await eventually(() => app.js(`!!document.querySelector(".launch canvas") || sessionStorage.getItem("fh-launch-shown") === "1"`), 5);
    // The Redmi has the system's "remove animations" on: then the app rightly skips it.
    const calm = await app.js(`matchMedia("(prefers-reduced-motion: reduce)").matches`);
    check(`${name}: the launch motion showed, or was skipped for reduced motion`, calm ? !seen : seen, calm ? "system reduced motion" : "");
    if (app === pc) {
      const painted = await drawn(pc, ".launch canvas");
      check("PC: the launch motion draws (if still caught on screen)", painted || !(await has(pc, ".launch")), painted ? "drawn" : "already over");
      if (painted) await pc.shot("m-w1-launch.png");
    }
    check(`${name}: and ends by itself`, await eventually(async () => !(await has(app, ".launch")), 5));
    check(`${name}: the internet comes on`, await eventually(async () => (await load(app)).internet === "on", 40));
  }
  await phone.js("location.reload()");
  await sleep(2500);
  check("phone: a reload doesn't show it again", !(await has(phone, ".launch")));

  const [pcCode, phoneCode] = [(await load(pc)).code, (await load(phone)).code];
  await pc.invoke("add_by_code", { code: phoneCode });
  await phone.invoke("add_by_code", { code: pcCode });
  check("they become contacts", await eventually(async () => (await contact(pc))?.relationship === "added" && (await contact(phone))?.relationship === "added", 90));
  check("linked over the internet", await eventually(async () => (await load(pc)).nearby.some((p) => p.route === "internet"), 120));

  // Verifying on the PC: Access Granted over the chat.
  await pc.click("Messages");
  const row = `[...document.querySelectorAll("li button")].find(b=>b.textContent.startsWith("phone_user"))`;
  await eventually(() => pc.js(`!!${row}`), 10);
  await pc.js(`${row}.click()`);
  check("PC: the contact shows online in the list", await has(pc, "li .online-dot"));
  check("phone: the contact shows online on the dashboard", await eventually(() => has(phone, ".people .online-dot"), 10));
  await phone.shot("m-p2-online.png");
  const opened = await eventually(() => has(pc, ".chat header"), 10);
  if (!opened) await pc.shot("m-w0-notopen.png");
  check("PC: the chat opened", opened);
  check("PC: no motion on opening the chat", !(await has(pc, ".moment")));
  await pc.js(`document.querySelector(".chat details").open = true`);
  await pc.click("The numbers match");
  check("PC: verifying shows Access Granted", await eventually(() => has(pc, ".moment canvas"), 5));
  await sleep(400);
  check("PC: it draws", await drawn(pc, ".moment canvas"));
  await pc.shot("m-w2-granted.png");
  check("PC: and goes away", await eventually(async () => !(await has(pc, ".moment")), 5));
  check("PC: online dot in the chat title", await has(pc, ".chat header .online-dot"));
  await pc.shot("m-w4-online.png");

  // A message on its way gets the small Transmitting motion (it may pass quickly).
  await phone.press("Messages");
  await phone.tap(`[...document.querySelectorAll("li button")].find(b=>b.textContent.startsWith("pc_user"))`);
  await phone.type("motioncheck", "textarea"); // the typing helper stops at a space
  await phone.tap(`document.querySelector("button[aria-label='Send']")`);
  const sawRelay = await eventually(() => has(phone, ".chat .motion-inline"), 4);
  await phone.shot("m-p0-sent.png");
  // Over a quick link the message can be delivered before the motion is seen; that is fine.
  check("phone: the message arrives", await eventually(async () => (await pc.invoke("messages", { limit: 20, id: (await contact(pc)).id })).some((m) => m.text === "motioncheck"), 30), sawRelay ? "motion seen on its way" : "delivered before the motion could be seen");
  if (sawRelay) await phone.shot("m-p1-relay.png");
  check("phone: no motion stays once delivered", await eventually(async () => !(await has(phone, ".chat .motion-inline")), 30));

  // Hidden text: the phone writes ||secret||, the PC shows noise until it is clicked.
  // adb's typing can't send "|", so the text goes in the way the page would see typing.
  await phone.js(`(() => { const box = document.querySelector(".chat textarea");
    Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, "value").set.call(box, "||secret42||");
    box.dispatchEvent(new Event("input", { bubbles: true })); })()`);
  await eventually(() => has(phone, "button[aria-label='Send']"), 5);
  await phone.tap(`document.querySelector("button[aria-label='Send']")`);
  check("PC: the hidden message arrives covered", await eventually(() => has(pc, ".chat .spoiler[role=button]"), 30));
  check("PC: its words are not on screen", !(await pc.js(`document.querySelector(".chat ol").textContent.includes("secret42")`)));
  await pc.shot("m-w5-hidden.png");
  await pc.js(`document.querySelector(".chat .spoiler[role=button]").click()`);
  check("PC: a click reveals it", await eventually(() => pc.js(`document.querySelector(".chat ol").textContent.includes("secret42")`), 3));
  await sleep(600);
  await pc.shot("m-w6-revealed.png");
  check("phone: its own hidden message is covered too", await has(phone, ".chat .spoiler[role=button]"));
  await phone.shot("m-p3-hidden.png");

  // 1.8.0 live location, phone to PC. A GPS fix indoors may not come, so the updates carry fixed
  // positions, sent the way live.ts sends them; the real GPS is tried and only reported.
  const fix = await phone.invoke("find_place").then((p) => `GPS fix within ${p.accuracy_m} m`, (code) => `no GPS fix (${code})`);
  check("phone: GPS tried for live location", true, fix);
  const pcAtPhone = (await contact(phone)).id;
  const session = "a1b2c3d4e5f60718293a4b5c6d7e8f90";
  const until = Date.now() + 15 * 60_000;
  const live = (latitude, first, end) => phone.invoke("send_place", { id: pcAtPhone, place: { latitude, longitude: 77.59, accuracy_m: 12,
    taken_at_ms: Date.now(), live_session: session, live_until_ms: end ? Date.now() : until, live_first: first } });
  await pc.js(`document.querySelector(".chat details").open = false`);
  await live(12.9701, true, false);
  check("PC: a live location card arrives", await eventually(() => has(pc, ".chat .live-place.on"), 30));
  await live(12.9755, false, false);
  await live(12.9799, false, false);
  check("PC: it moves to the newest position", await eventually(() => pc.js(`document.querySelector(".chat .live-place")?.textContent.includes("12.97990")`), 30));
  check("PC: one card for the whole session", await pc.js(`document.querySelectorAll(".chat .live-place").length === 1`));
  await pc.shot("m-w7-live.png");
  await live(12.9800, false, true);
  check("PC: stopping shows it ended", await eventually(() => pc.js(`/Ended/.test(document.querySelector(".chat .live-place")?.textContent ?? "")`), 30));
  check("PC: no Stop button on someone else's live location", !(await pc.js(`[...document.querySelectorAll(".chat .live-place button")].some(b => b.textContent === "Stop sharing")`)));
  await pc.shot("m-w8-live-ended.png");

  check("no page problems on the PC", pc.problems.length === 0, pc.problems.join(" | "));
  check("no page problems on the phone", phone.problems.length === 0, phone.problems.join(" | "));

  // The phone goes away: Connection Lost in the PC's chat title.
  await phone.stop(); phone = undefined;
  resetPhone();
  const lost = await eventually(() => has(pc, ".chat header .motion-inline"), 120);
  check("PC: losing the link shows Connection Lost", lost);
  if (lost) await pc.shot("m-w3-lost.png");
  check("PC: the online dot goes away", await eventually(async () => !(await has(pc, ".online-dot")), 10));
} finally {
  await pc?.stop(); await phone?.stop();
  resetPhone();
  removeFolders([data, webview]);
  finish();
}
