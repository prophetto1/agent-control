// Build the frontend first. No tray, default pipe, provider account or real adapter.
import assert from "node:assert/strict";
import { spawn, spawnSync } from "node:child_process";
import { createHash, randomUUID } from "node:crypto";
import { copyFileSync, existsSync, mkdtempSync, readFileSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { basename, dirname, join } from "node:path";
import { setTimeout as sleep } from "node:timers/promises";
import { fileURLToPath } from "node:url";

assert.equal(process.platform, "win32");
const root = fileURLToPath(new URL("../../", import.meta.url));
const opts = {windowsHide: true, encoding: "utf8"};
function binary(target, ...args) {
  const result = spawnSync("cargo", ["test", "--locked", "--no-run", "--message-format=json", ...args],
    {...opts, cwd: root, maxBuffer: 32 * 1024 * 1024});
  if (result.error) throw result.error;
  const messages = result.stdout.trim().split(/\r?\n/).map(s => JSON.parse(s));
  if (result.status) throw new Error(result.stderr + messages.map(m => m.message?.rendered).join(""));
  const bin = messages.find(m => m.executable && m.target.name === target)?.executable;
  assert.ok(bin);
  return bin;
}
const fixture = binary("lifetime", "-p", "ac-host", "--test", "lifetime");
const desktop = binary("app_lib", "--manifest-path", "app/src-tauri/Cargo.toml",
  "--features", "tauri/custom-protocol", "--lib");
const ns = randomUUID();
const parent = realpathSync(tmpdir());
const dir = mkdtempSync(join(parent, "ac-chat-test-"));
const env = {
  SystemRoot: process.env.SystemRoot, WINDIR: process.env.WINDIR, PATH: dir,
  APPDATA: dir, LOCALAPPDATA: dir, TEMP: dir, TMP: dir, USERPROFILE: dir,
  AC_CHAT_TEST_DIR: dir, AC_CHAT_TEST_PIPE: ns, AC_TEST_PIPE_ID: ns,
  WEBVIEW2_USER_DATA_FOLDER: join(dir,"WebView"),
};
const children = new Set();
function launch(exe, args, phase) {
  const p = spawn(exe, args, {cwd: dir, env: {...env, AC_CHAT_TEST_PHASE: phase}, windowsHide: true,
    stdio: ["ignore","pipe","pipe"]});
  children.add(p);
  let output = "";
  for (const stream of [p.stdout, p.stderr]) stream.on("data", b => {output += b});
  p.on("error", err => {output += err.message});
  p.done = new Promise(resolve => p.once("close", code => {
    children.delete(p);
    resolve({code,output});
  }));
  return p;
}
function cli(...args) {
  const r = spawnSync(fixture, [ns, ...args], {...opts, cwd: dir, env, timeout: 10000});
  assert.equal(r.status, 0, r.error?.message ?? r.stderr);
  return JSON.parse(r.stdout);
}
async function waitUntil(check, timeout, label) {
  const deadline = Date.now() + timeout;
  while (!check()) {
    assert.ok(Date.now() < deadline, "Timeout at " + label);
    await sleep(50);
  }
}
const pids = [];
let host, before, reopened;
function read() {
  const list = cli("chat-list",host);
  assert.equal(list.host,host);
  assert.equal(list.conversations.length,1);
  const [chat] = list.conversations;
  assert.equal(chat.profile,"hermes");
  assert.match(chat.remote_id,/^fixture-\d+$/);
  assert.equal(process.kill(Number(chat.remote_id.slice(8)),0),true);
  const frame = cli("chat-read",host,chat.session,"0");
  assert.equal(frame.status,"transcript");
  assert.deepEqual(frame.conversation,chat);
  assert.equal(frame.gap,false);
  assert.equal(frame.end,frame.events.length);
  return frame;
}
async function run(phase) {
  const child = launch(desktop, ["--ignored","--exact","chat_smoke::embedded_chat",
    "--nocapture","--test-threads=1"], phase);
  assert.ok(child.pid && !pids.includes(child.pid));
  pids.push(child.pid);
  if (phase !== "close") {
    await waitUntil(() => existsSync(join(dir,phase + ".waiting")) || !children.has(child),30000,phase);
    if (children.has(child)) {
      const sample = read();
      assert.ok(sample.conversation.active);
      if (phase === "open") before = sample;
      else reopened = sample;
      assert.equal(child.exitCode,null);
      writeFileSync(join(dir,phase + ".observed"),"");
    }
  }
  await waitUntil(() => !children.has(child),30000,phase);
  const {code,output} = await child.done;
  assert.equal(code,0,phase + "\n" + output);
  assert.match(output,/chat smoke: passed/);
}
try {
  copyFileSync(fixture,join(dir,"hermes.exe"));
  const server = launch(fixture,[ns,"serve"],"host");
  await waitUntil(() => {
    try { host = cli("list").host; return !!host; }
    catch { return false; }
  },10000,"host");
  await run("open");
  const gone = read();
  assert.deepEqual(gone,before);
  assert.equal(gone.events.length,3);
  await run("resume");
  assert.deepEqual(reopened,before);
  const after = read();
  assert.deepEqual(after.conversation,{...before.conversation,active:null});
  assert.deepEqual(after.events.slice(0,3),gone.events);
  const second = after.events[4]?.turn;
  const first = before.conversation.active;
  assert.ok(second && second !== first);
  assert.deepEqual(after.events.map(e=>e.turn),[first,first,first,first,second,second,second,second]);
  assert.deepEqual(after.events.map(e=>e.event),[
    {kind:"prompt",text:"wait"}, {kind:"assistant",text:"reply "}, {kind:"assistant",text:"wait"},
    {kind:"end",reason:"cancelled"}, {kind:"prompt",text:"follow up"},
    {kind:"assistant",text:"reply "}, {kind:"assistant",text:"follow up"}, {kind:"end",reason:"end_turn"},
  ]);
  await run("close");
  const closed = cli("chat-list",host);
  assert.deepEqual(closed,{status:"conversations",host,conversations:[]});
  assert.deepEqual(cli("list"),{status:"running",host,terminals:[]});
  const shutdown = cli("shutdown",host);
  assert.equal(shutdown.status,"shutting_down");
  await waitUntil(() => !children.has(server),10000,"shutdown");
  assert.equal((await server.done).code,0);
  const sha256 = file => createHash("sha256").update(readFileSync(file)).digest("hex");
  console.log(JSON.stringify({fixture:"deterministic ACP",host,serverPid:server.pid,
    testDesktopSha256:sha256(desktop),hostAndCliSha256:sha256(fixture),desktopPids:pids,
    beforeExit:before,desktopExited:gone,reopened,afterFollowUp:after,closed,shutdown},null,2));
} finally {
  for (const p of children) p.kill();
  await Promise.all([...children].map(p => p.done));
  assert.equal(dirname(realpathSync(dir)),parent);
  assert.equal(realpathSync(dir),dir);
  assert.ok(basename(dir).startsWith("ac-chat-test-"));
  rmSync(dir,{recursive:true,maxRetries:10,retryDelay:200});
}
