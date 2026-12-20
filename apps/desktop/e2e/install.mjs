// Installs an APK and taps "Install" on Xiaomi's prompt, only if that prompt is
// for FINAL-HOPE. Use it only on a phone whose owner agreed to this.
// Refuses to replace the real app unless "--real-app" is given.
// Usage: node e2e/install.mjs <apk> [--real-app]
import { execFileSync, spawn } from "node:child_process";
import { join } from "node:path";
import { sh, sleep, TEST_APP } from "./devices.mjs";

const [apk, realApp] = process.argv.slice(2);
const aapt = join(process.env.ANDROID_HOME, "build-tools", "36.0.0", "aapt2.exe");
const name = execFileSync(aapt, ["dump", "packagename", apk]).toString().trim();
const wanted = realApp === "--real-app" ? "app.finalhope.messenger" : TEST_APP;
if (name !== wanted) throw new Error(`this APK is ${name}, expected ${wanted}`);
sh("input keyevent 224");
const child = spawn(join(process.env.ANDROID_HOME, "platform-tools", "adb.exe"), ["install", "-r", apk], { stdio: "inherit" });
let done = false;
child.on("exit", (code) => { done = true; process.exitCode = code ?? 1; });
for (let i = 0; i < 100 && !done; i++) {
  await sleep(300);
  if (!sh("dumpsys window | grep -E mCurrentFocus || true").includes("AdbInstallActivity")) continue;
  const ui = sh("uiautomator dump /data/local/tmp/fh-ui.xml >/dev/null 2>&1; cat /data/local/tmp/fh-ui.xml; rm -f /data/local/tmp/fh-ui.xml");
  if (!ui.includes("FINAL-HOPE")) { console.log("the prompt is not for FINAL-HOPE; not touching it"); continue; }
  const at = ui.match(/text="Install"[^>]*?bounds="\[(\d+),(\d+)\]\[(\d+),(\d+)\]"/);
  if (!at) { console.log("no Install button found"); continue; }
  const [x1, y1, x2, y2] = at.slice(1).map(Number);
  sh(`input tap ${(x1 + x2) >> 1} ${(y1 + y2) >> 1}`);
  console.log("tapped Install");
  await sleep(1500);
}
