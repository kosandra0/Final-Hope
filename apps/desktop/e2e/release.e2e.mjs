// Messages both ways between the Windows test build and a RELEASE build on the phone.
// A release build can't be debugged, so this only reads and taps the phone's screen.
// Usage: node e2e/release.e2e.mjs <test exe> <scratch folder> wifi|bluetooth
import { mkdtempSync } from "node:fs";
import { join } from "node:path";
import { check, finish, removeFolders, resetPhone, sh, sleep, startWindows, TEST_APP } from "./devices.mjs";

const [exe, scratch, kind] = process.argv.slice(2);
const label = kind === "bluetooth" ? "Bluetooth" : "local Wi-Fi";
const [data, webview] = ["data", "webview"].map((name) => mkdtempSync(join(scratch, `release-${name}-`)));

const screen = () => sh("uiautomator dump /data/local/tmp/fh-ui.xml >/dev/null 2>&1; cat /data/local/tmp/fh-ui.xml; rm -f /data/local/tmp/fh-ui.xml");
const find = (xml, wanted) => {
  for (const node of xml.match(/<node [^>]*>/g) ?? []) {
    if (!node.includes(`package="${TEST_APP}"`) || !wanted(node)) continue;
    const [x1, y1, x2, y2] = node.match(/bounds="\[(\d+),(\d+)\]\[(\d+),(\d+)\]"/).slice(1).map(Number);
    if (x2 > x1 && y2 > y1) return [(x1 + x2) >> 1, (y1 + y2) >> 1];
  }
};
const shows = (text) => (node) => node.includes(`text="${text}`);
const field = (node) => node.includes('class="android.widget.EditText"');
const waitFor = async (wanted, seconds = 30) => {
  for (const end = Date.now() + seconds * 1000; Date.now() < end;) {
    const at = find(screen(), wanted);
    if (at) return at;
    await sleep(300);
  }
};
const tap = async (wanted, what) => {
  // The dashboard is longer than the phone's screen, so scroll down until it shows.
  let at = await waitFor(wanted, 10);
  for (let i = 0; !at && i < 4; i++) {
    sh("input swipe 360 1150 360 450 300");
    at = await waitFor(wanted, 4);
  }
  if (!at) throw new Error(`not on the phone's screen: ${what}`);
  sh(`input tap ${at[0]} ${at[1]}`);
  await sleep(1000);
};

resetPhone();
let pc;
try {
  check("the phone has a release build", !sh(`dumpsys package ${TEST_APP}`).includes("DEBUGGABLE"));
  pc = await startWindows(exe, data, webview, scratch);
  await pc.until("Choose a username");
  await pc.invoke("create_profile", { username: "pc_user" });
  sh(`am start -W -n ${TEST_APP}/app.finalhope.messenger.MainActivity`);
  await tap(field, "the username field");
  sh("input text phone_user"); sh("input keyevent 66");
  check("profile created", !!(await waitFor(shows("Short code"))));
  await tap(shows(`Turn on ${label}`), `Turn on ${label}`);
  await pc.invoke(kind === "bluetooth" ? "set_bluetooth" : "set_lan", { enabled: true });
  const began = Date.now();
  check("the PC finds the phone", await pc.until("Add phone_user", 120) || (await pc.invoke("load")).nearby.length === 1, `${Date.now() - began} ms`);
  await pc.click("Add phone_user");
  await pc.until("Send");
  await pc.fill("textarea", "Hello release");
  await pc.enter();
  const sent = Date.now();
  const delivered = await pc.until("· Delivered", 60);
  check("the PC message is delivered", delivered, `${Date.now() - sent} ms${delivered ? "" : `: ${(await pc.text()).slice(-250)}`}`);
  await tap(shows("Messages"), "Messages");
  await tap(shows("pc_user"), "the chat");
  check("the phone shows it", !!(await waitFor(shows("Hello release"))));
  await tap(shows("Accept pc_user"), "Accept");
  await tap(field, "the message field");
  sh("input text Reply%sfrom%srelease");
  await tap(shows("Send"), "Send");
  check("the reply arrives on the PC", await pc.until("Reply from release", 60));
} finally {
  await pc?.stop();
  resetPhone();
  removeFolders([data, webview]);
}
finish();
