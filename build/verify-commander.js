#!/usr/bin/env node
/**
 * Desktop Commander 代理门禁(零依赖静态)。
 *
 * 为什么需要它:launcher 以 include_str! 编进 exe,app/src 的 node --check 扫不到;
 * 状态白名单与 launcher 打印的 DC_ 哨兵只靠字符串约定对齐,
 * 改任何一边都可能断在另一边还不报错(AGENTS.md 6.4「验证脚本腐烂」)。
 * 这里钉住六件事,任何一件烂了就红:
 *   1. handshake-order   stdin 握手先于任何 spawn —— 进程树必须先进 kill-on-close
 *                        Job 再放行 npm(AGENTS.md 8.12:先放行再入 Job 会逃逸进程树);
 *   2. pinned-version    固定版本钉死且只有一处,不许出现漂浮的包名@版本字面量;
 *   3. windows-hide      所有 spawn 都 windowsHide:true,不许弹出可见 cmd 窗口;
 *   4. sentinel-wiring   launcher 的每个 DC_ 哨兵在状态白名单有文案,
 *                        白名单也不许留 launcher 已不打的死哨兵;
 *   5. autostart-wiring  自启接线在位:startup.rs 按 config.commander_autostart 调
 *                        commander_start 并带 CONFIG_BROKEN 守卫;config.rs 字段与
 *                        默认值(commander_autostart: true)在位;
 *   6. switch-trio       前端开关三件套齐全:index.html 控件、commander.js 绑定、
 *                        app-update.js 的 syncStaticControls 同步。
 *
 * 双向验证:--self-test 对每条检查喂贴近真实失败的坏样本,必须判红(AGENTS.md 2.1.1)。
 * 另外对 launcher 跑 node --check —— 它不在 app/src 语法门覆盖范围内。
 */
const fs = require("fs");
const path = require("path");
const { spawnSync } = require("child_process");

const ROOT = path.resolve(__dirname, "..");
const LAUNCHER = "app/src-tauri/src/commander-launch.cjs";
const STATE = "app/src-tauri/src/commander/state.rs";
const STARTUP = "app/src-tauri/src/startup.rs";
const CONFIG = "app/core/src/config.rs";
const HTML = "app/src/index.html";
const UI = "app/src/commander.js";
const UPDATE = "app/src/app-update.js";
const FILES = [LAUNCHER, STATE, STARTUP, CONFIG, HTML, UI, UPDATE];

// 每条检查返回 null(通过)或失败原因。全部只依赖文件内容,--self-test 才能喂坏样本。
const CHECKS = [
  {
    id: "handshake-order",
    fn(parts) {
      const s = parts[LAUNCHER];
      const wait = s.indexOf('process.stdin.once("data"');
      if (wait < 0) return "找不到 stdin 握手,进程树归属顺序失去锚点";
      const firstSpawn = s.search(/(?:^|[^.\w])spawn\(/);
      if (firstSpawn < 0) return "launcher 里没有任何 spawn,代理链路断了";
      if (firstSpawn < wait) return "spawn 出现在 stdin 握手之前,子进程可能逃出 kill-on-close Job";
      return null;
    },
  },
  {
    id: "pinned-version",
    fn(parts) {
      const s = parts[LAUNCHER];
      if (!/const VERSION = "0\.3\.4";/.test(s)) return "固定版本钉死被改掉,依赖版本会漂移";
      if (!s.includes("`${PKG}@${VERSION}`")) return "安装规格没有用 PKG@VERSION 组合,版本钉不住";
      if (/@wonderwhy-er\/desktop-commander@\d/.test(s)) {
        return "出现了带版本号的包名字面量,与 VERSION 钉死形成两处真相";
      }
      return null;
    },
  },
  {
    id: "windows-hide",
    fn(parts) {
      const s = parts[LAUNCHER];
      const spawns = (s.match(/(?:^|[^.\w])spawn\(/g) || []).length;
      const hidden = (s.match(/windowsHide: true/g) || []).length;
      if (spawns < 1) return "launcher 没有任何 spawn";
      if (hidden < spawns) return `spawn ${spawns} 处但 windowsHide:true 只有 ${hidden} 处,会弹出可见 cmd`;
      if (s.includes("windowsHide: false")) return "出现 windowsHide:false";
      return null;
    },
  },
  {
    id: "sentinel-wiring",
    fn(parts) {
      const sent = [...new Set(parts[LAUNCHER].match(/DC_[A-Z_]+/g) || [])];
      if (!sent.length) return "launcher 没有任何 DC_ 哨兵,状态白名单无从接线";
      const missing = sent.filter((t) => !parts[STATE].includes(t));
      if (missing.length) return `launcher 哨兵在状态白名单缺文案:${missing.join(", ")}`;
      const stale = [...new Set(parts[STATE].match(/DC_[A-Z_]+/g) || [])]
        .filter((t) => !sent.includes(t));
      if (stale.length) return `状态白名单留了 launcher 已不打的哨兵:${stale.join(", ")}`;
      return null;
    },
  },
  {
    id: "autostart-wiring",
    fn(parts) {
      const st = parts[STARTUP];
      if (!st.includes("config.commander_autostart")) return "startup.rs 没按 commander_autostart 自启";
      if (!st.includes("commander::commander_start")) return "startup.rs 没调 commander_start";
      if (!st.includes("CONFIG_BROKEN")) return "自启缺 CONFIG_BROKEN 守卫,配置损坏时默认值不可信";
      const cfg = parts[CONFIG];
      if (!cfg.includes("pub commander_autostart: bool")) return "config.rs 缺 commander_autostart 字段";
      if (!cfg.includes("commander_autostart: true")) return "config.rs 默认值不是开(用户裁决:默认自启)";
      return null;
    },
  },
  {
    id: "switch-trio",
    fn(parts) {
      const id = "cfgCommanderAutostart";
      const miss = [];
      if (!parts[HTML].includes(`id="${id}"`)) miss.push("index.html 控件");
      if (!parts[UI].includes(`getElementById("${id}")`) || !parts[UI].includes("autostart.onclick")) {
        miss.push("commander.js 绑定");
      }
      if (!parts[UPDATE].includes(`setSwitch("${id}"`)) miss.push("app-update.js 同步");
      if (miss.length) return `开关三件套缺失:${miss.join("、")}`;
      return null;
    },
  },
];

function runChecks(parts) {
  return CHECKS
    .map((c) => ({ id: c.id, fail: c.fn(parts) }))
    .filter((r) => r.fail);
}

function selfTest() {
  const real = {};
  for (const rel of FILES) real[rel] = fs.readFileSync(path.join(ROOT, rel), "utf8");
  const mutations = [
    {
      id: "handshake-order",
      want: "把 spawn 提到握手前面",
      make: (parts) => ({ ...parts, [LAUNCHER]: `const early = spawn(process.execPath, ["-v"]);\n` + real[LAUNCHER] }),
    },
    {
      id: "pinned-version",
      want: "把安装规格改成漂浮包名",
      make: (parts) => ({ ...parts, [LAUNCHER]: real[LAUNCHER].replace("`${PKG}@${VERSION}`", "PKG") }),
    },
    {
      id: "windows-hide",
      want: "把 windowsHide 改成 false",
      make: (parts) => ({ ...parts, [LAUNCHER]: real[LAUNCHER].replace(/windowsHide: true/g, "windowsHide: false") }),
    },
    {
      id: "sentinel-wiring",
      want: "把白名单里的 DC_PREPARE_TIMEOUT 改名",
      make: (parts) => ({
        ...parts,
        [STATE]: real[STATE].replace('"DC_PREPARE_TIMEOUT"', '"DC_REMOVED"'),
      }),
    },
    {
      id: "autostart-wiring",
      want: "把 startup.rs 的自启判断改名",
      make: (parts) => ({ ...parts, [STARTUP]: real[STARTUP].replace("config.commander_autostart", "config.removed") }),
    },
    {
      id: "switch-trio",
      want: "把 syncStaticControls 里的开关改名",
      make: (parts) => ({ ...parts, [UPDATE]: real[UPDATE].replace('setSwitch("cfgCommanderAutostart"', 'setSwitch("cfgRemoved"') }),
    },
  ];
  let bad = 0;
  for (const m of mutations) {
    const got = runChecks(m.make(real));
    const hit = got.some((r) => r.id === m.id);
    if (hit) {
      console.log(`  ok   自检判红:${m.id}(${m.want})`);
    } else {
      bad++;
      console.error(`  FAIL 自检没有判红:${m.id}(${m.want}),命中=[${got.map((r) => r.id).join(", ") || "无"}]`);
    }
  }
  // 原始样本必须全绿:证明判红来自坏样本本身,不是检查恒红。
  const clean = runChecks(real);
  if (clean.length) {
    bad++;
    console.error(`  FAIL 当前真实文件本就红:${clean.map((r) => r.id).join(", ")}`);
  } else {
    console.log("  ok   真实文件全绿(哨兵不是恒红)");
  }
  process.exit(bad ? 1 : 0);
}

function main() {
  if (process.argv.includes("--self-test")) { selfTest(); return; }
  const parts = {};
  for (const rel of FILES) parts[rel] = fs.readFileSync(path.join(ROOT, rel), "utf8");
  const bad = runChecks(parts);
  const syntax = spawnSync(process.execPath, ["--check", path.join(ROOT, LAUNCHER)], { encoding: "utf8" });
  if (syntax.status !== 0) {
    bad.push({ id: "syntax", fail: `launcher 语法检查失败:${(syntax.stderr || syntax.stdout || "").trim().slice(0, 300)}` });
  }
  if (bad.length) {
    console.error("FAIL Desktop Commander 门禁:");
    for (const r of bad) console.error(`  [${r.id}] ${r.fail}`);
    process.exit(1);
  }
  console.log("ok Desktop Commander 门禁:握手顺序/版本钉死/隐藏窗口/哨兵接线/自启接线/开关三件套");
}

main();
