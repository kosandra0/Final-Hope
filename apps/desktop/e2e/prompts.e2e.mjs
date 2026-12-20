// Turning Bluetooth on in the app leads through Android's own questions, starting with the phone's Bluetooth off.
// Usage: node e2e/prompts.e2e.mjs <existing temp folder>
import { check, finish, resetPhone, sh, sleep, startPhone, TEST_APP } from "./devices.mjs";

const [scratch] = process.argv.slice(2);
const radio = () => sh("settings get global bluetooth_on") !== "0";
const hadRadio = radio();
const screen = () => sh("uiautomator dump /data/local/tmp/fh-ui.xml >/dev/null 2>&1; cat /data/local/tmp/fh-ui.xml; rm -f /data/local/tmp/fh-ui.xml");
/** Waits for one of Android's own windows and answers it. */
async function answer(words, button, file, phone) {
  for (let i = 0; i < 12; i++) {
    const ui = screen();
    if (words.test(ui) && !ui.includes(`package="${TEST_APP}"`)) {
      phone.shot(file);
      const at = ui.match(new RegExp(`text="(?:${button})"[^>]*?bounds="\\[(\\d+),(\\d+)\\]\\[(\\d+),(\\d+)\\]"`, "i"));
      if (!at) return false;
      const [x1, y1, x2, y2] = at.slice(1).map(Number);
      sh(`input tap ${(x1 + x2) >> 1} ${(y1 + y2) >> 1}`);
      await sleep(1500);
      return true;
    }
    await sleep(500);
  }
  phone.shot(file);
  return false;
}

resetPhone();
let phone;
try {
  // Android lets nobody switch it off silently either, so its question is answered here.
  sh("am start -a android.bluetooth.adapter.action.REQUEST_DISABLE");
  await answer(/bluetooth/i, "Allow|Turn off|Yes|OK", "b0-turn-off.png", { shot() {} });
  for (let i = 0; i < 20 && radio(); i++) await sleep(500);
  check("the phone's Bluetooth is off before the test", !radio());
  phone = await startPhone(scratch);
  await phone.until("Choose a username");
  await phone.fill("input", "phone_user");
  await phone.js("document.querySelector('.online input').click()");
  await phone.click("Create identity");
  await phone.until("Turn on Bluetooth");
  check("the app sees that it is off", (await phone.invoke("bluetooth_needs")) === "turn_on");
  await phone.press("Turn on Bluetooth");
  check("Android asks to turn Bluetooth on", await answer(/bluetooth/i, "Allow|Turn on|Yes|OK", "b1-turn-on.png", phone));
  for (let i = 0; i < 20 && !radio(); i++) await sleep(500);
  check("the phone's Bluetooth is on", radio());
  check("Android asks for the location permission", await answer(/location/i, "Allow only while using the app|While using the app|Allow", "b2-location.png", phone));
  check("the permission is given", /ACCESS_FINE_LOCATION: granted=true/.test(sh(`dumpsys package ${TEST_APP}`)));
  await sleep(2500);
  check("nothing is missing any more", (await phone.invoke("bluetooth_needs")) === "ALLOWED" || sh("settings get secure location_mode") === "0", `${await phone.invoke("bluetooth_needs")}`);
  check("Bluetooth is on in the app", (await phone.invoke("load")).bluetooth === "on");
  phone.shot("b3-after.png");
} finally {
  await phone?.stop();
  if (hadRadio && !radio()) console.log("LEFT OFF: turn the phone's Bluetooth on again");
  resetPhone();
}
finish();
