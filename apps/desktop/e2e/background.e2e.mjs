// The phone app keeps receiving while it is not on screen, if the person allows it.
// Never turns the screen off: the phone would lock.
// Usage: node e2e/background.e2e.mjs <test build .exe> <existing temp folder> <wifi|bluetooth>
import { mkdtempSync } from "node:fs";
import { join } from "node:path";
import { check, finish, resetPhone, sh, sleep, startPhone, startWindows, TEST_APP, removeFolders } from "./devices.mjs";

const [exe, scratch, kind] = process.argv.slice(2);
const command = { wifi: "set_lan", bluetooth: "set_bluetooth" }[kind];
const data = mkdtempSync(join(scratch, "back-"));
const webview = mkdtempSync(join(scratch, "back-webview-"));
const until = async (test, seconds = 60) => {
  for (let i = 0; i < seconds * 4; i++) { if (await test()) return true; await sleep(250); }
  return false;
};
/** This app's notifications on screen now. The system also lists old ones elsewhere. */
const notes = () => {
  const shown = sh("dumpsys notification --noredact").split("Notification List:")[1].split("Snoozed notifications:")[0];
  return shown.split("NotificationRecord(").slice(1).map((n) => n.split("StatusBarNotification(")[0]).filter((n) => n.includes(`pkg=${TEST_APP} `));
};
const messageNotes = () => notes().filter((n) => n.includes("channel=messages"));

resetPhone();
let pc, phone;
try {
  pc = await startWindows(exe, data, webview, scratch);
  phone = await startPhone(scratch);
  await pc.until("Choose a username"); await phone.until("Choose a username");
  await pc.invoke("create_profile", { username: "pc_user" });
  await phone.invoke("create_profile", { username: "phone_user" });
  await phone.invoke(command, { enabled: true }); await pc.invoke(command, { enabled: true });
  let ids;
  check("linked", await until(async () => {
    const [b, a] = [(await pc.invoke("load")).nearby[0], (await phone.invoke("load")).nearby[0]];
    return (ids = a && b && [b.id, a.id]);
  }, 120));
  await pc.invoke("add_contact", { id: ids[0] }); await phone.invoke("add_contact", { id: ids[1] });
  const send = (text) => pc.invoke("send_text", { id: ids[0], text });
  const delivered = async (text, seconds) => {
    const began = Date.now();
    const ok = await until(async () => (await pc.invoke("messages", { limit: 500, id: ids[0] })).find((m) => m.text === text)?.state === "delivered", seconds);
    return [ok, `${Date.now() - began} ms`];
  };

  await send("on screen");
  check("delivered while on screen", ...(await delivered("on screen")));
  check("no notification while on screen", messageNotes().length === 0);
  check("no background notification unless asked", notes().length === 0);
  await phone.press("Settings");
  await phone.pressLabel("Stay connected after the app is closed or swiped away");
  check("turning it on shows the permanent notification", await until(() => notes().length === 1, 5));
  phone.shot("b1-setting.png");

  sh("input keyevent 3");
  await sleep(45_000);
  await send("secret in background");
  check("delivered after 45 s in the background", ...(await delivered("secret in background")));
  check("one message notification", await until(() => messageNotes().length === 1, 5));
  check("the notification holds no name and no text", !/secret|pc_user/.test(notes().join()));

  phone.close();
  const task = sh("dumpsys activity activities").match(new RegExp(`TaskRecord\\{\\S+ #(\\d+) A=${TEST_APP.replaceAll(".", "\\.")}`))?.[1];
  const stack = sh("am stack list").split("Stack id=").find((s) => s.includes(`${TEST_APP}/`))?.match(/^\d+/)?.[0];
  if (stack) sh(`am stack remove ${stack}`);
  await sleep(15_000);
  check("removed from the recent apps", Boolean(stack) && !sh("am stack list").includes(`${TEST_APP}/`), `task ${task}`);
  check("still running", sh(`pidof ${TEST_APP} || true`) !== "");
  await send("after swiping away");
  check("delivered after it was swiped away", ...(await delivered("after swiping away")));

  phone = await startPhone(scratch);
  await phone.until("Your identity", 20);
  const texts = (await phone.invoke("messages", { limit: 500, id: ids[1] })).map((m) => m.text);
  check("everything is there when opened again", JSON.stringify(texts) === JSON.stringify(["on screen", "secret in background", "after swiping away"]), JSON.stringify(texts));
  check("opening the app removes the message notification", messageNotes().length === 0);
  await phone.invoke(command, { enabled: false });
  check("turning the connection off removes the permanent one", await until(() => notes().length === 0, 5));
} finally {
  await pc?.stop(); await phone?.stop();
  resetPhone();
  removeFolders([data, webview]);
}
finish();
