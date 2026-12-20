// Two people who only exchanged codes talk over the internet: first with the phone on Wi-Fi, then on mobile data.
// Usage: node e2e/internet.e2e.mjs <test build .exe> <existing temp folder>
// The mobile part uses a little of the phone's data. Its Wi-Fi and data settings are put back at the end.
import { mkdtempSync } from "node:fs";
import { join } from "node:path";
import { check, finish, removeFolders, resetPhone, sh, sleep, startPhone, startWindows } from "./devices.mjs";

const [exe, scratch] = process.argv.slice(2);
const [data, webview] = ["data", "webview"].map((name) => mkdtempSync(join(scratch, `internet-${name}-`)));
const snapshot = (app) => app.invoke("load");
const eventually = async (test, seconds = 90) => {
  for (let i = 0; i < seconds * 5; i++) { if (await test()) return true; await sleep(200); }
  return false;
};
const linked = async (app) => (await snapshot(app)).nearby.some((peer) => peer.route === "internet");
const contact = async (app) => (await snapshot(app)).conversations[0];
const texts = async (app) => (await app.invoke("messages", { limit: 100, id: (await contact(app)).id })).map((m) => `${m.text} ${m.outgoing ? m.state : ""}`.trim());
const hadData = sh("settings get global mobile_data") === "1";
const hadWifi = sh("settings get global wifi_on") !== "0";

async function exchange(pc, phone, name) {
  let began = Date.now();
  check(`${name}: they find each other`, await eventually(async () => (await linked(pc)) && (await linked(phone))), `${Date.now() - began} ms`);
  began = Date.now();
  await pc.invoke("send_text", { id: (await contact(pc)).id, text: `${name} from pc` });
  await phone.invoke("send_text", { id: (await contact(phone)).id, text: `${name} from phone` });
  check(`${name}: both messages are delivered`, await eventually(async () =>
    (await texts(pc)).includes(`${name} from phone`) && (await texts(phone)).includes(`${name} from pc`)
    && (await texts(pc)).includes(`${name} from pc delivered`) && (await texts(phone)).includes(`${name} from phone delivered`)), `${Date.now() - began} ms`);
}

resetPhone();
let pc, phone;
try {
  [pc, phone] = [await startWindows(exe, data, webview, scratch), await startPhone(scratch)];
  for (const [app, name] of [[pc, "pc_user"], [phone, "phone_user"]]) {
    await app.until("Choose a username");
    await app.fill("input", name);
    await app.click("Create identity");
    check(`${name}: the internet is on from the start, as ticked`, await eventually(async () => (await snapshot(app)).internet === "on", 40));
    check(`${name}: nothing else is on`, (await snapshot(app)).lan === "off" && (await snapshot(app)).bluetooth === "off");
  }
  const codes = [(await snapshot(pc)).code, (await snapshot(phone)).code];
  await pc.until("Add someone far away");
  await pc.fill("#their-code", `Here is my code: ${codes[1]} see you`);
  await pc.click("Add person");
  check("the PC waits for the phone", await pc.until("Waiting for them to come online"));
  await pc.shot("i1-codes.png");
  await phone.fill("#their-code", codes[0]);
  await phone.click("Add person");
  phone.shot("i2-codes.png");
  check("entering both codes makes contacts", await eventually(async () => (await contact(pc))?.relationship === "added" && (await contact(phone))?.relationship === "added"));
  await exchange(pc, phone, "Wi-Fi");
  await pc.shot("i3-linked.png"); phone.shot("i4-linked.png");

  if (sh("getprop gsm.sim.state").includes("LOADED")) {
    sh("svc data enable"); sh("svc wifi disable");
    check("the phone is on mobile data", await eventually(() => /NetworkAgentInfo \[MOBILE.*CONNECTED\/CONNECTED/.test(sh("dumpsys connectivity | grep 'NetworkAgentInfo \\[MOBILE'")), 40));
    await sleep(8000);
    // A SIM card without a data plan connects, but nothing ever answers.
    const answers = sh("echo | timeout 8 nc -w 6 1.1.1.1 80 >/dev/null 2>&1; ping -c 2 -W 4 1.1.1.1 | grep -c 'bytes from'  || true") !== "0";
    if (answers) {
      await exchange(pc, phone, "Mobile");
      phone.shot("i5-mobile.png");
    } else {
      console.log("NOT TESTED: this SIM card gives no internet");
      check("the phone says that it has no internet", await eventually(async () => (await snapshot(phone)).internet === "waiting"));
    }
    sh("svc wifi enable");
    if (!hadData) sh("svc data disable");
    await sleep(12000);
    await exchange(pc, phone, "Wi-Fi again");
  } else console.log("SKIPPED mobile data: no SIM card");

  await phone.invoke("set_internet", { enabled: false });
  check("turning it off ends the link", await eventually(async () => !(await linked(pc)) && !(await linked(phone))));
  for (const [app, name] of [[pc, "PC"], [phone, "phone"]]) check(`no page errors on the ${name}`, app.problems.length === 0, app.problems.join(" "));
} finally {
  if (hadWifi) sh("svc wifi enable");
  sh(`svc data ${hadData ? "enable" : "disable"}`);
  await pc?.stop(); await phone?.stop();
  resetPhone();
  removeFolders([data, webview]);
}
finish();
