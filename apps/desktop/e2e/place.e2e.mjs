// Sharing a place once, between the Windows app and the phone.
// Never prints or photographs the phone's real position.
// Usage: node e2e/place.e2e.mjs <test build .exe> <existing temp folder> <wifi|bluetooth>
import { mkdtempSync } from "node:fs";
import { join } from "node:path";
import { check, finish, resetPhone, sh, sleep, startPhone, startWindows, TEST_APP, removeFolders } from "./devices.mjs";

const [exe, scratch, kind] = process.argv.slice(2);
const command = kind === "wifi" ? "set_lan" : "set_bluetooth";
const [data, webview] = ["data", "webview"].map((name) => mkdtempSync(join(scratch, `place-${name}-`)));
const snapshot = (app) => app.invoke("load");
const eventually = async (test, seconds = 60) => {
  for (let i = 0; i < seconds * 5; i++) { if (await test()) return true; await sleep(200); }
  return false;
};
const granted = () => /ACCESS_FINE_LOCATION: granted=true/.test(sh(`dumpsys package ${TEST_APP}`));

resetPhone();
let pc, phone;
try {
  [pc, phone] = [await startWindows(exe, data, webview, scratch), await startPhone(scratch)];
  for (const [app, name] of [[pc, "pc_user"], [phone, "phone_user"]]) {
    await app.until("Choose a username");
    await app.invoke("create_profile", { username: name });
  }
  for (const app of [phone, pc]) await app.invoke(command, { enabled: true });
  check("linked", await eventually(async () => (await snapshot(pc)).nearby.length === 1 && (await snapshot(phone)).nearby.length === 1));
  for (const [app, name] of [[phone, "pc_user"], [pc, "phone_user"]]) { await app.until(`Add ${name}`); await app.click(`Add ${name}`); await sleep(1000); }
  // Over Bluetooth, Android 10 needs location to scan, so it was asked for when Bluetooth was turned on.
  const askable = kind !== "bluetooth";
  if (askable) check("no location permission was asked for so far", !granted());
  else check("location was granted for Bluetooth scanning", granted());

  // The PC types one in.
  await pc.click("Share a place");
  check("the PC has no button to find itself", (await pc.js(pc.button("Use my position") + " === undefined")) === true);
  await pc.fill("#coordinates", "-12.5, 77.25");
  await pc.click("Review place");
  check("the PC shows it first", await pc.until("Send this place to phone_user?"));
  await pc.shot("p1-review.png");
  check("nothing is sent yet", (await snapshot(phone)).conversations[0].last_place === false);
  await pc.click("Send place");
  check("the phone shows it", await phone.until("-12.50000, 77.25000"));
  check("and that it was typed", await phone.until("Typed in"));
  check("the PC sees the delivery", await pc.until("Delivered"));
  await phone.press("Share a place");
  phone.shot("p2-phone.png");
  check("no sideways scrolling", await phone.js("document.documentElement.scrollWidth<=innerWidth"));
  check("touch targets are at least 48px high", await phone.js(`[...document.querySelectorAll("button,summary,input")].filter(e=>e.offsetParent).every(e=>e.getBoundingClientRect().height>=48)`));

  // The phone asks for permission only now.
  if (askable) {
  await phone.press("Use my position");
  check("Android asks the person", await eventually(() => /GrantPermissionsActivity|permissioncontroller|packageinstaller/i.test(sh("dumpsys activity activities | grep -m1 mResumedActivity || true")), 10));
  await sleep(1000);
  const screen = sh("uiautomator dump /sdcard/fh-ui.xml >/dev/null; cat /sdcard/fh-ui.xml; rm /sdcard/fh-ui.xml");
  const deny = screen.match(/permission_deny_button"[^>]*bounds="\[(\d+),(\d+)\]\[(\d+),(\d+)\]"/).slice(1).map(Number);
  sh(`input tap ${(deny[0] + deny[2]) / 2} ${(deny[1] + deny[3]) / 2}`);
  check("a refusal is explained", await phone.until("may not use your location", 10));
  check("the chat still works", (await phone.invoke("send_text", { id: (await snapshot(phone)).conversations[0].id, text: "still here" })) === "ALLOWED" && await pc.until("still here"));
  }

  sh(`pm grant ${TEST_APP} android.permission.ACCESS_FINE_LOCATION`);
  const began = Date.now();
  await phone.press("Use my position");
  const answered = await phone.until((page) => page.includes("Send this place to pc_user?") || page.includes("No GPS position was found"), 110);
  const found = (await phone.text()).includes("Send this place to pc_user?");
  check("the search ends with a position or an honest answer", answered, `${found ? "found" : "not found"} after ${Math.round((Date.now() - began) / 1000)} s`);
  check("GPS is released again", !new RegExp(`Request.*${TEST_APP}`).test(sh("dumpsys location | sed -n '/Location Listeners/,/Active Records/p' || true")));
  if (found) {
    check("a found place is not sent by itself", (await pc.invoke("messages", { limit: 500, id: (await snapshot(pc)).conversations[0].id })).filter((m) => m.place && !m.outgoing).length === 0);
    await phone.press("Send place");
    check("the PC shows how exact it is", await pc.until("Within about"));
  }
  for (const [app, name] of [[pc, "PC"], [phone, "phone"]]) check(`no page errors on the ${name}`, app.problems.length === 0, app.problems.join(" "));
} finally {
  await pc?.stop(); await phone?.stop();
  resetPhone();
  removeFolders([data, webview]);
}
finish();
