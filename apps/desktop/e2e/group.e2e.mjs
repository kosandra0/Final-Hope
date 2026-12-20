// A group of three devices: the Windows app, the phone, and a third device
// (lan_peer, also on this computer), through the real screens.
// Usage: node e2e/group.e2e.mjs <test build .exe> <lan_peer.exe> <existing temp folder>
import { spawn } from "node:child_process";
import { mkdtempSync } from "node:fs";
import { join } from "node:path";
import { check, finish, resetPhone, sleep, startPhone, startWindows, removeFolders } from "./devices.mjs";

const [exe, peerExe, scratch] = process.argv.slice(2);
const [data, webview, third] = ["data", "webview", "third"].map((name) => mkdtempSync(join(scratch, `group-${name}-`)));
const snapshot = (app) => app.invoke("load");
const names = async (app) => (await snapshot(app)).nearby.map((n) => n.username).sort().join();
const group = async (app) => (await snapshot(app)).groups[0];
const eventually = async (test, seconds = 40) => {
  for (let i = 0; i < seconds * 5; i++) { if (await test()) return true; await sleep(200); }
  return false;
};
/** Joins groups by itself and answers group messages with "echo: ...". */
const startThird = async () => {
  const child = spawn(peerExe, [third, "third_user", "here"]);
  const app = { output: "" };
  child.stdout.on("data", (d) => { app.output += d; });
  child.stderr.on("data", (d) => console.log("third stderr:", String(d).slice(0, 300)));
  await eventually(() => app.output.includes("READY"));
  app.port = app.output.match(/HERE (\d+)/)?.[1];
  app.stop = () => new Promise((r) => { if (child.exitCode !== null || child.signalCode !== null) return r(); child.on("exit", r); child.kill(); });
  return app;
};

resetPhone();
let pc, phone, peer;
try {
  [pc, phone] = [await startWindows(exe, data, webview, scratch), await startPhone(scratch)];
  for (const [app, name] of [[pc, "pc_user"], [phone, "phone_user"]]) {
    await app.until("Choose a username");
    await app.invoke("create_profile", { username: name });
  }
  for (const app of [phone, pc]) await app.invoke("set_lan", { enabled: true });
  peer = await startThird();
  check("the PC and the phone are connected", await eventually(async () => (await names(pc)).includes("phone_user")));
  await pc.invoke("connect_to", { address: `127.0.0.1:${peer.port}` });
  check("all three are connected", await eventually(async () => (await names(pc)) === "phone_user,third_user" && (await names(phone)) === "pc_user,third_user", 60));
  for (const [app, others] of [[pc, ["phone_user", "third_user"]], [phone, ["pc_user", "third_user"]]]) {
    for (const name of others) {
      await app.click("Dashboard");
      await app.until(`Add ${name}`);
      await app.click(`Add ${name}`);
      await sleep(800);
    }
  }

  // The PC makes the group.
  await pc.click("Messages");
  await pc.click("New group");
  await pc.until("Name of the group");
  await pc.fill("#group-name", "Street 5");
  await pc.js(`[...document.querySelectorAll("fieldset input")].forEach((box) => box.click())`);
  await pc.shot("g1-new.png");
  await pc.click("Create group");
  check("the PC opens the new group", await pc.until("Nobody else has joined yet.") || await pc.until("in the group"));

  // The phone joins by touch.
  check("the phone is invited", await eventually(async () => (await group(phone))?.status === "invited"));
  await phone.press("Messages");
  if (await phone.js(`Boolean(document.querySelector(".chat"))`)) await phone.press("Back");
  check("the list says so", await phone.until("You are invited"));
  phone.shot("g2-list.png");
  await phone.press("Street 5");
  check("the phone sees who invites", await phone.until("pc_user invites you to this group"));
  check("it can't write before joining", (await phone.js(`document.querySelector("textarea") === null`)) === true);
  phone.shot("g3-invited.png");
  await phone.press("Join group");
  check("all three are in", await eventually(async () => {
    const groups = [await group(pc), await group(phone)];
    return groups.every((g) => g.status === "member" && g.members.filter((m) => m.joined).length === 3);
  }));

  let began = Date.now();
  await pc.until("3 in the group");
  await pc.fill("textarea", "meet at five");
  await pc.click("Send");
  check("the PC sees both deliveries", await pc.until("Delivered to 2 of 2", 20), `${Date.now() - began} ms`);
  check("the phone shows it", await phone.until("meet at five"));
  check("and the third member's answer", await phone.until("echo: meet at five"));
  await phone.type("on%smy%sway", "textarea");
  await phone.hideKeyboard();
  await phone.press("Send");
  check("the PC shows the phone's answer", await pc.until((page) => /on my way/i.test(page)));
  check("with the sender's name", await pc.until("phone_user"));
  check("both deliveries on the phone", await phone.until("Delivered to 2 of 2", 20));
  await phone.press("People in this group");
  phone.shot("g4-phone.png");
  check("no sideways scrolling", await phone.js("document.documentElement.scrollWidth<=innerWidth"));
  check("touch targets are at least 48px high", await phone.js(`[...document.querySelectorAll("button,.check,summary")].filter(e=>e.offsetParent).every(e=>e.getBoundingClientRect().height>=48)`),
    await phone.js(`[...document.querySelectorAll("button,.check,summary")].filter(e=>e.offsetParent&&e.getBoundingClientRect().height<48).map(e=>e.textContent.slice(0,20)+Math.round(e.getBoundingClientRect().height)).join()`));
  check("the phone can't change the group", (await phone.invoke("remove_from_group", { group: (await group(phone)).id, id: (await group(phone)).members[2].id })) === "refused: not_allowed");
  check("private chats stay empty", (await snapshot(phone)).conversations.every((c) => c.last_text === null));

  // One member is away, and is then removed.
  await peer.stop();
  check("the third device is gone", await eventually(async () => (await names(pc)) === "phone_user", 60));
  await pc.fill("textarea", "third is away");
  await pc.click("Send");
  check("the PC shows who has it", await pc.until("Delivered to 1 of 2", 20));
  await pc.js(`[...document.querySelectorAll(".copies summary")].at(-1).click()`);
  check("and who does not", await pc.until("third_user: Waiting to connect"));
  await pc.shot("g5-partial.png");
  await pc.click("People in this group");
  await pc.click("Remove third_user");
  check("two are left", await pc.until("2 in the group"));
  peer = await startThird();
  await pc.invoke("connect_to", { address: `127.0.0.1:${peer.port}` });
  check("the third device hears that it was removed", await eventually(() => peer.output.includes("GROUP Street 5 removed"), 60));
  await pc.fill("textarea", "only for members");
  await pc.click("Send");
  check("the next message goes to one person", await pc.until("Delivered to 1 of 1", 20));
  await sleep(2000);
  check("the removed member got neither", !/third is away|only for members/.test(peer.output));

  await phone.press("Leave group");
  check("leaving asks first", (await group(phone)).status === "member");
  await phone.press("Leave now");
  check("the phone has left", await phone.until("You left"));
  check("the PC knows", await pc.until("1 in the group"));
  phone.shot("g6-left.png");
  // Deleting is for this device only.
  await phone.press("Delete group from this device");
  await phone.press("Delete messages");
  check("deleting asks first", await phone.until("This can't be undone"));
  phone.shot("g7-delete.png");
  await phone.press("Delete now");
  check("the group is gone from the phone", await eventually(async () => (await snapshot(phone)).groups.length === 0, 10));
  check("the list is shown again", await phone.until("New group"));
  check("the PC keeps its messages", (await pc.invoke("group_messages", { limit: 200, group: (await group(pc)).id })).length >= 4);
  for (const [app, name] of [[pc, "PC"], [phone, "phone"]]) check(`no page errors on the ${name}`, app.problems.length === 0, app.problems.join(" "));
} finally {
  await pc?.stop(); await phone?.stop(); await peer?.stop();
  resetPhone();
  removeFolders([data, webview, third]);
}
finish();
