// Drives the Windows test build and the phone app for the end-to-end tests.
import { execFileSync, spawn } from "node:child_process";
import { rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";

export const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

/** The usernames that tests choose. */
const OURS = /^(pc|phone|third)_user$/;

let failed = 0;
export const check = (name, ok, extra = "") => {
  console.log(ok ? "PASS" : "FAIL", name, extra);
  if (!ok) failed++;
};
export const finish = () => {
  console.log(failed ? `${failed} FAILED` : "ALL PASSED");
  process.exitCode = failed ? 1 : 0;
};

/** Deletes a test's own folders. Windows can hold them for a while, which is no failure of the app. */
export function removeFolders(folders) {
  for (const folder of folders) {
    try {
      rmSync(folder, { recursive: true, force: true, maxRetries: 10, retryDelay: 500 });
    } catch (error) {
      console.log("left behind:", folder, error.code);
    }
  }
}

/** Connects to the page of a debuggable WebView. */
async function attach(port, prepare = () => true) {
  let page;
  for (let i = 0; i < 150 && !page; i++) {
    await sleep(200);
    if (!prepare()) continue;
    page = await fetch(`http://127.0.0.1:${port}/json`).then((r) => r.json()).then((l) => l.find((t) => t.type === "page"), () => undefined);
  }
  if (!page) throw new Error("the app did not expose its page");
  const ws = new WebSocket(page.webSocketDebuggerUrl);
  await new Promise((r, no) => { ws.onopen = r; ws.onerror = no; });
  let id = 0;
  const waiting = new Map();
  const problems = [];
  ws.onmessage = (m) => {
    const j = JSON.parse(m.data);
    if (j.id) waiting.get(j.id)?.(j.result);
    else if (j.method === "Runtime.exceptionThrown" || (j.method === "Log.entryAdded" && j.params.entry.level === "error")) problems.push(JSON.stringify(j.params).slice(0, 300));
  };
  const send = (method, params = {}) => new Promise((r) => { waiting.set(++id, r); ws.send(JSON.stringify({ id, method, params })); });
  await send("Runtime.enable"); await send("Log.enable"); await send("Page.enable");
  const js = async (expression) => {
    const r = await send("Runtime.evaluate", { expression, awaitPromise: true, returnByValue: true });
    return r.exceptionDetails ? `THROWN ${r.exceptionDetails.exception?.description ?? r.exceptionDetails.exception?.value}` : r.result.value;
  };
  // A window that has just opened can still be on about:blank.
  const ready = async () => (await js('"__TAURI_INTERNALS__" in window && document.readyState === "complete"')) === true;
  for (let i = 0; !(await ready()); i++) {
    if (i === 100) throw new Error("the app's page did not load");
    await sleep(100);
  }
  const text = () => js("document.body.innerText");
  const until = async (wanted, seconds = 10) => {
    for (let i = 0; i < seconds * 10; i++) {
      const now = String(await text());
      if (typeof wanted === "string" ? now.includes(wanted) : wanted(now)) return true;
      await sleep(100);
    }
    return false;
  };
  const button = (name) => `[...document.querySelectorAll("button,summary")].find(b=>b.textContent.startsWith(${JSON.stringify(name)}))`;
  const click = (name) => js(`(${button(name)} ?? (()=>{throw Error("no button ${name}")})()).click()`);
  const fill = async (selector, value) => {
    await js(`document.querySelector(${JSON.stringify(selector)}).focus()`);
    await js("document.activeElement.select()");
    await send("Input.insertText", { text: value });
  };
  const call = (command, args = {}) => js(`window.__TAURI_INTERNALS__.invoke(${JSON.stringify(command)},${JSON.stringify(args)}).then(v=>v===undefined||v===null?"ALLOWED":v,e=>"refused: "+e)`);
  // Real people can use the app nearby during a test. Their devices are none of its business.
  const invoke = async (command, args) => {
    const answer = await call(command, args);
    if (answer?.nearby) answer.nearby = answer.nearby.filter(({ username }) => OURS.test(username));
    return answer;
  };
  return { js, text, until, button, click, fill, invoke, send, problems, close: () => ws.close() };
}

export async function startWindows(exe, data, webview, scratch) {
  const PORT = 9347;
  const child = spawn(exe, [], { env: { ...process.env, FINALHOPE_TEST_DATA: data, WEBVIEW2_USER_DATA_FOLDER: webview } });
  child.stderr.on("data", (d) => console.log("stderr:", String(d).slice(0, 300)));
  // Ends the app with its WebView2 processes: on Windows, kill() ends only the app itself,
  // and a WebView left behind keeps the test folders locked.
  const endTree = () => { try { execFileSync("taskkill", ["/T", "/F", "/PID", String(child.pid)], { stdio: "ignore" }); } catch { child.kill(); } };
  const app = await attach(PORT).catch((error) => { endTree(); throw error; });
  const enter = async () => {
    for (const type of ["keyDown", "keyUp"]) await app.send("Input.dispatchKeyEvent", { type, key: "Enter", code: "Enter", windowsVirtualKeyCode: 13, text: type === "keyDown" ? "\r" : undefined });
  };
  const shot = async (file) => writeFileSync(join(scratch, file), Buffer.from((await app.send("Page.captureScreenshot")).data, "base64"));
  const stop = async () => {
    app.close();
    const done = child.exitCode === null ? new Promise((r) => child.on("exit", r)) : Promise.resolve();
    endTree();
    await done;
    await sleep(1500);
  };
  /**
   * On a computer the paper clip opens the system's file window, which a test can't use, so a
   * file is put straight into the hidden "File to send" input; a place has its own button.
   */
  const attachTo = async (choice) => {
    if (choice === "Place") await app.js(`document.querySelector("button[aria-label='Share a place']").click()`);
  };
  return { ...app, enter, shot, stop, attach: attachTo };
}

const ADB = join(process.env.ANDROID_HOME, "platform-tools", "adb.exe");
export const adb = (...args) => execFileSync(ADB, args, { maxBuffer: 64 << 20, stdio: ["ignore", "pipe", "pipe"] });
export const sh = (command) => adb("shell", command).toString().trim();

/** Tests use this separate copy, never the real app and its data. */
export const TEST_APP = "app.finalhope.messenger.test";
export const inApp = (command) => sh(`run-as ${TEST_APP} sh -c '${command}'`);
export const phoneFiles = () => inApp("find . -type f 2>/dev/null || true").split(/\s+/);

export function resetPhone() {
  if (!sh("dumpsys window policy").includes("showing=false")) throw new Error("unlock the phone first");
  sh("input keyevent 224");
  sh(`pm clear ${TEST_APP}`);
  // "be-found" or "both": the phone searches over Bluetooth too. Until Android 11 that needs this permission.
  if (["be-found", "both"].includes(process.env.FINALHOPE_TEST_BLUETOOTH)) sh(`pm grant ${TEST_APP} android.permission.ACCESS_FINE_LOCATION`);
}

export async function startPhone(scratch) {
  const PORT = 9348;
  sh(`am start -W -n ${TEST_APP}/app.finalhope.messenger.MainActivity`);
  const app = await attach(PORT, () => {
    const pid = sh(`pidof ${TEST_APP} || true`);
    if (pid) adb("forward", `tcp:${PORT}`, `localabstract:webview_devtools_remote_${pid}`);
    return pid;
  });
  // Real touches, so layout, insets and the keyboard are exercised.
  const tap = async (expression) => {
    const at = await app.js(`(()=>{const e=${expression};e.scrollIntoView({block:"nearest"});const r=e.getBoundingClientRect();return [r.x+r.width/2,r.y+r.height/2]})()`);
    await app.send("Input.dispatchTouchEvent", { type: "touchStart", touchPoints: [{ x: at[0], y: at[1] }] });
    await app.send("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] });
    await sleep(700);
  };
  const press = (name) => tap(app.button(name));
  /** A finger held on an element for `ms`, sliding by each [dx, dy] in `moves` first. */
  const hold = async (expression, ms, moves = []) => {
    const [x, y] = await app.js(`(()=>{const r=(${expression}).getBoundingClientRect();return [r.x+r.width/2,r.y+r.height/2]})()`);
    await app.send("Input.dispatchTouchEvent", { type: "touchStart", touchPoints: [{ x, y }] });
    for (const [dx, dy] of moves) {
      await sleep(120);
      await app.send("Input.dispatchTouchEvent", { type: "touchMove", touchPoints: [{ x: x + dx, y: y + dy }] });
    }
    await sleep(ms);
    await app.send("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] });
    await sleep(500);
  };
  /** The paper clip next to the message box, then one of its choices. */
  const attachTo = async (choice) => {
    await tap(`document.querySelector("button[aria-label='Attach']")`);
    await tap(`[...document.querySelectorAll("[role=menuitem]")].find(b=>b.textContent===${JSON.stringify(choice)})`);
  };
  const pressLabel = (name) => tap(`[...document.querySelectorAll("label")].find(l=>l.textContent.includes(${JSON.stringify(name)}))`);
  const type = async (text, selector = "input:not([type=checkbox])") => {
    await tap(`document.querySelector(${JSON.stringify(selector)})`);
    await app.js("document.activeElement.select()");
    sh(`input text ${text}`);
    await sleep(500);
  };
  const hideKeyboard = async () => { sh("input keyevent 111"); await sleep(500); };
  const enter = () => sh("input keyevent 66");
  const shot = (file) => writeFileSync(join(scratch, file), adb("exec-out", "screencap", "-p"));
  const stop = async () => { app.close(); sh(`am force-stop ${TEST_APP}`); await sleep(1000); };
  return { ...app, tap, press, hold, attach: attachTo, pressLabel, type, hideKeyboard, enter, shot, stop };
}
