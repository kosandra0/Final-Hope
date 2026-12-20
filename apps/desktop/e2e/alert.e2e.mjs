// Emergency alerts between the Windows app and the phone, through the real screens.
// Usage: node e2e/alert.e2e.mjs <test build .exe> <existing temp folder> <wifi|bluetooth>
import { mkdtempSync } from "node:fs";
import { join } from "node:path";
import { check, finish, resetPhone, sh, sleep, startPhone, startWindows, TEST_APP, removeFolders } from "./devices.mjs";

const [exe, scratch, kind] = process.argv.slice(2);
const command = kind === "wifi" ? "set_lan" : "set_bluetooth";
const [data, webview] = ["data", "webview"].map((name) => mkdtempSync(join(scratch, `alert-${name}-`)));
const snapshot = (app) => app.invoke("load");
const eventually = async (test, seconds = 60) => {
  for (let i = 0; i < seconds * 5; i++) { if (await test()) return true; await sleep(200); }
  return false;
};
/** Notifications shown now, not old ones that the system also lists. */
const notes = (channel) => {
  const shown = sh("dumpsys notification --noredact").split("Notification List:")[1].split("Snoozed notifications:")[0];
  return shown.split("NotificationRecord(").slice(1).map((n) => n.split("StatusBarNotification(")[0])
    .filter((n) => n.includes(`pkg=${TEST_APP} `) && n.includes(`channel=${channel}`));
};

resetPhone();
let pc, phone;
try {
  [pc, phone] = [await startWindows(exe, data, webview, scratch), await startPhone(scratch)];
  for (const [app, name] of [[pc, "pc_user"], [phone, "phone_user"]]) {
    await app.until("Choose a username");
    await app.invoke("create_profile", { username: name });
    check(`${name}: nobody to alert yet`, (await app.invoke("send_alert", { alert: "help", text: "" })) === "refused: alert_no_contacts");
  }
  for (const app of [phone, pc]) await app.invoke(command, { enabled: true });
  check("linked", await eventually(async () => (await snapshot(pc)).nearby.length === 1 && (await snapshot(phone)).nearby.length === 1));
  // Through the buttons, so that the pages know about it.
  for (const [app, name] of [[phone, "pc_user"], [pc, "phone_user"]]) { await app.until(`Add ${name}`); await app.click(`Add ${name}`); await sleep(1000); }

  // The phone sends one by touch.
  await phone.press("Emergency");
  check("says it can't reach emergency services", await phone.until("can't reach emergency services"));
  phone.shot("e1-compose.png");
  check("no sideways scrolling", await phone.js("document.documentElement.scrollWidth<=innerWidth"));
  check("every main button fits its label", await phone.js(`[...document.querySelectorAll("nav button")].every(b=>b.scrollWidth<=b.clientWidth)`));
  check("touch targets are at least 48px high", await phone.js(`[...document.querySelectorAll("button,.check")].every(e=>e.getBoundingClientRect().height>=48)`));
  await phone.pressLabel("I need help");
  await phone.type("near%sthe%sbridge", "textarea");
  await phone.hideKeyboard();
  await phone.press("Review alert");
  check("the review names who gets it", await phone.until("To your contacts (1): pc_user. Connected now: 1."));
  phone.shot("e2-review.png");
  check("nothing is sent before confirming", (await pc.invoke("alerts")).length === 0);
  await pc.click("Dashboard");
  const began = Date.now();
  await phone.press("Send alert");
  check("the PC shows the alert at once", await pc.until("Emergency alert from a contact"), `${Date.now() - began} ms`);
  await pc.click("Show alert");
  check("with sender and text", (await pc.until("phone_user: I need help")) && (await pc.until((page) => /near the bridge/i.test(page))) && (await pc.until("Not verified")));
  await pc.shot("e3-received.png");
  check("the phone knows it was delivered", await phone.until("Delivered to 1 of 1"));
  phone.shot("e4-sent.png");
  check("a second alert straight away is refused", (await phone.invoke("send_alert", { alert: "help", text: "" })) === "refused: alert_too_soon");

  // The phone receives one in the background.
  // It stays on this page. Nothing may count as read while nobody looks.
  await phone.invoke("set_background", { enabled: true });
  sh("input keyevent 3");
  await sleep(5000);
  await pc.invoke("send_alert", { alert: "medical", text: "secret place" });
  check("the phone notifies in the background", await eventually(() => notes("alerts").length === 1, 20));
  check("the alert is still unread", (await phone.invoke("load")).unread_alerts === 1);
  check("the notification holds no name and no text", notes("alerts").every((n) => !n.includes("secret") && !n.includes("pc_user") && n.includes("Emergency alert from a contact")));
  phone.close();
  phone = await startPhone(scratch);
  check("opening the app removes the notification", await eventually(() => notes("alerts").length === 0, 10));
  check("and shows the alert", await phone.until("secret place"));
  phone.shot("e5-received.png");
  for (const [app, name] of [[pc, "PC"], [phone, "phone"]]) check(`no page errors on the ${name}`, app.problems.length === 0, app.problems.join(" "));
} finally {
  await pc?.stop(); await phone?.stop();
  resetPhone();
  removeFolders([data, webview]);
}
finish();
