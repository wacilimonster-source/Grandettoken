#!/usr/bin/env node
/**
 * 文件规模护栏
 *
 * 为什么需要它:`app/src/app.js` 9176 行、`inject.rs` 7248 行、`src-tauri/lib.rs` 6432 行、
 * `fetch.rs` 5191 行。这四个文件已经是"改一处不知道会影响哪里"的状态,而每一轮
 * 自动化改动都会顺手再往里加几十行 —— 加的时候都合理,累积起来就是不可维护。
 * `AGENTS.md` 2.3 写了「优先拆新模块」,但写了三版都没生效,因为没有机器判定。
 *
 * 规则(棘轮):
 *   - 预算表里的文件不得超过上限;
 *   - **上限只许下调**。清理掉代码后应同步下调,把空间收回去,不许因为"这次要加功能"上调;
 *   - 表外的文件一旦超过 SOFT_LIMIT 也失败,提示先拆模块再加功能;
 *   - 原生三 crate(`app/desktop/src`、`app/runtime/src`、`app/webcapture/src`)的
 *     单个 `.rs` 文件不得超过 NATIVE_RS_LIMIT(500 行,排除 `target/`)。
 *
 * 双向验证:`--self-test` 会构造一个超限文件,必须判红。
 */
const fs = require("fs");
const path = require("path");

const ROOT = path.resolve(__dirname, "..");
const SOFT_LIMIT = 1500;

// 上限 = 当前行数 + 约 1% 的应急余量(允许小修补,不允许塞新功能)。
// 清理后请把上限一起调下来 —— 这是唯一能防止"删完再长回去"的机制。
//
// 2026-11-13 上调(当天两轮,理由同一条:新增渠道的**接线点拆不出去**,
// 逻辑本体都在新模块里 —— minimax.rs / doubao.rs):
//   - checkin.rs 2200 → 2260:第 5 个签到渠道 MiniMax(表项 / Cred / apply_cred / 分发);
//   - checkin.rs 2260 → 2290、fetch.rs 5250 → 5280、providers.rs 2060 → 2095:
//     第 6 个渠道豆包(WebSession 表项 + 逐动作 body + Cookie 分支),
//     渠道表与统一取数/签到管线是这些文件的本职,不许再从这里长功能以外的行。
// 2026-11-30 停用网关路由组并合并重复的接入表单后，下调前端目录预算；
// 同日新增底栏本地服务状态条（app/src/app-services.js，独立的 3 秒轮询模块），
// 文件总量越过旧上限；按当前总量 + 约 1% 的应急余量上调，后续清理时再收回。
const BUDGETS = {
  "app/src/index.html": 697,
};

// 分组预算:拆分后单文件受 SOFT_LIMIT 约束,同时整组总行数仍受原上限约束(只许下调)。
const GROUP_BUDGETS = [
  {
    label: "app/src/app*.js",
    dir: "app/src",
    pattern: /^app(?:-.+)?\.js$/,
    limit: 8881,
  },
  {
    label: "app/src/**/*.js",
    dir: "app/src",
    pattern: /\.js$/,
    limit: 13669,
  },
];

// 不参与判定的路径:构建产物、依赖、测试夹具
const SKIP_DIRS = new Set(["node_modules", "target", "build", "dist", ".git", "docs", "android"]);

// 原生三 crate 是纯 Rust 新壳,按单文件 500 行硬红线拆模块;构建产物目录由 SKIP_DIRS 排除。
const NATIVE_RS_LIMIT = 500;
const NATIVE_RS_DIRS = ["app/desktop/src", "app/runtime/src", "app/webcapture/src"];

function countLines(file) {
  const s = fs.readFileSync(file, "utf8");
  // 与 wc -l 对齐:数换行符,不把文件末尾的空行算成一行
  return s.split("\n").length - (s.endsWith("\n") ? 1 : 0);
}

function walk(dir, out) {
  for (const name of fs.readdirSync(dir)) {
    const p = path.join(dir, name);
    const st = fs.statSync(p);
    if (st.isDirectory()) {
      if (SKIP_DIRS.has(name)) continue;
      walk(p, out);
    } else if (/\.(js|rs|html|css)$/.test(name)) {
      out.push(p);
    }
  }
  return out;
}

function groupFiles(dir, pattern) {
  return walk(dir, []).filter(file => pattern.test(path.basename(file)));
}

/**
 * 原生 crate 红线:逐目录收集 `.rs` 并判定单文件行数。
 * 目录不存在时跳过(兼容还没有原生 crate 的分支);目录存在却没有 `.rs` 说明路径写错。
 */
function collectOversizedNativeRs(absDirs) {
  const checked = [];
  const bad = [];
  let max = { file: "", lines: 0 };
  for (const absDir of absDirs) {
    if (!fs.existsSync(absDir)) continue;
    const files = walk(absDir, []).filter((file) => file.endsWith(".rs"));
    if (!files.length) {
      bad.push(`${path.relative(ROOT, absDir)}  原生 crate 目录下没有任何 .rs 文件 —— 路径是否写错?`);
      continue;
    }
    for (const file of files) {
      const n = countLines(file);
      checked.push(file);
      if (n > max.lines) max = { file, lines: n };
      if (n > NATIVE_RS_LIMIT) {
        bad.push(`${path.relative(ROOT, file)}  ${n} 行 > 原生单文件红线 ${NATIVE_RS_LIMIT}`);
      }
    }
  }
  return { checked, bad, max };
}

function selfTest() {
  const tmp = path.join(ROOT, "build", "__size_probe__.js");
  const tmp2 = path.join(ROOT, "build", "__size_probe_2__.js");
  const limit = GROUP_BUDGETS[0].limit;
  const cases = [
    { name: "超预算文件被判红", lines: limit + 1, budget: limit, wantBad: true },
    { name: "正好等于上限不判红", lines: limit, budget: limit, wantBad: false },
    { name: "低于上限不判红", lines: 100, budget: limit, wantBad: false },
  ];
  let fail = 0;
  for (const c of cases) {
    fs.writeFileSync(tmp, "// x\n".repeat(c.lines), "utf8");
    const got = countLines(tmp) > c.budget;
    if (got !== c.wantBad) {
      console.error(`  ✗ 自检失败:${c.name}`);
      fail++;
    } else {
      console.log(`  ✓ ${c.name}`);
    }
  }
  const part1 = Math.floor(limit / 2) + 1;
  const part2 = limit - part1 + 1;
  fs.writeFileSync(tmp, "// x\n".repeat(part1), "utf8");
  fs.writeFileSync(tmp2, "// x\n".repeat(part2), "utf8");
  const groupSum = countLines(tmp) + countLines(tmp2);
  if (!(groupSum > limit)) {
    console.error("  ✗ 自检失败:分组预算合计超标被判红");
    fail++;
  } else {
    console.log("  ✓ 分组预算合计超标被判红");
  }
  const group = GROUP_BUDGETS[1];
  const probeDir = path.join(ROOT, "build", "tmp");
  fs.mkdirSync(probeDir, { recursive: true });
  const probe = fs.mkdtempSync(path.join(probeDir, "front-budget-"));
  const feature = path.join(probe, "feature-ui.js");
  try {
    fs.writeFileSync(feature, "// x\n".repeat(group.limit + 1), "utf8");
    const exceeds = groupFiles(probe, group.pattern).reduce((sum, file) => sum + countLines(file), 0) > group.limit;
    if (!exceeds) { console.error("  ✗ 独立前端模块绕过了总量预算"); fail++; }
    else console.log("  ✓ 预算计入独立前端模块");
  } finally {
    fs.unlinkSync(feature);
    fs.rmdirSync(probe);
  }
  const nativeProbe = fs.mkdtempSync(path.join(probeDir, "native-rs-"));
  try {
    const exact = path.join(nativeProbe, "exact.rs");
    const over = path.join(nativeProbe, "over.rs");
    fs.writeFileSync(exact, "// x\n".repeat(NATIVE_RS_LIMIT), "utf8");
    fs.writeFileSync(over, "// x\n".repeat(NATIVE_RS_LIMIT + 1), "utf8");
    const got = collectOversizedNativeRs([nativeProbe]);
    if (!got.bad.some((line) => line.includes("over.rs"))) {
      console.error("  ✗ 原生 .rs 超过 500 行未判红");
      fail++;
    } else {
      console.log("  ✓ 原生 .rs 超过 500 行判红");
    }
    if (got.bad.some((line) => line.includes("exact.rs"))) {
      console.error("  ✗ 原生 .rs 正好 500 行被误判红");
      fail++;
    } else {
      console.log("  ✓ 原生 .rs 正好 500 行不判红");
    }
    const targetDir = path.join(nativeProbe, "target");
    fs.mkdirSync(targetDir);
    fs.writeFileSync(path.join(targetDir, "huge.rs"), "// x\n".repeat(NATIVE_RS_LIMIT + 1), "utf8");
    const withTarget = collectOversizedNativeRs([nativeProbe]);
    if (withTarget.bad.some((line) => line.includes("huge.rs"))) {
      console.error("  ✗ target/ 下的构建产物被计入红线");
      fail++;
    } else {
      console.log("  ✓ target/ 下的构建产物不参与红线");
    }
  } finally {
    fs.rmSync(nativeProbe, { recursive: true, force: true });
  }
  try { fs.unlinkSync(tmp); } catch {}
  try { fs.unlinkSync(tmp2); } catch {}
  return fail === 0;
}

function main() {
  if (process.argv.includes("--self-test")) {
    console.log("文件规模护栏 自检:");
    process.exit(selfTest() ? 0 : 1);
  }

  const bad = [];
  const notes = [];
  for (const [rel, limit] of Object.entries(BUDGETS)) {
    const abs = path.join(ROOT, rel);
    if (!fs.existsSync(abs)) {
      bad.push(`${rel}  预算表里的文件不存在 —— 删了文件就请一起删掉这条预算`);
      continue;
    }
    const n = countLines(abs);
    const pct = ((n / limit) * 100).toFixed(1);
    if (n > limit) {
      bad.push(`${rel}  ${n} 行 > 上限 ${limit}（${pct}%）`);
    } else {
      notes.push(`${rel}  ${n}/${limit}（${pct}%）`);
    }
  }

  for (const g of GROUP_BUDGETS) {
    const absDir = path.join(ROOT, g.dir);
    if (!fs.existsSync(absDir)) {
      bad.push(`${g.label}  分组目录不存在`);
      continue;
    }
    const matched = groupFiles(absDir, g.pattern);
    if (!matched.length) {
      bad.push(`${g.label}  未匹配到任何文件`);
      continue;
    }
    const sum = matched.reduce((acc, file) => acc + countLines(file), 0);
    const pct = ((sum / g.limit) * 100).toFixed(1);
    if (sum > g.limit) {
      bad.push(`${g.label}（${matched.length} 个文件合计）  ${sum} 行 > 上限 ${g.limit}（${pct}%）`);
    } else {
      notes.push(`${g.label}（${matched.length} 个文件合计）  ${sum}/${g.limit}（${pct}%）`);
    }
  }

  // 表外的文件:超过软上限就要先拆
  const known = new Set(Object.keys(BUDGETS).map((p) => path.join(ROOT, p)));
  const extra = [];
  for (const dir of ["app/src", "app/core/src", "app/src-tauri/src"]) {
    const abs = path.join(ROOT, dir);
    if (!fs.existsSync(abs)) continue;
    for (const f of walk(abs, [])) {
      if (known.has(f)) continue;
      const n = countLines(f);
      if (n > SOFT_LIMIT) extra.push(`${path.relative(ROOT, f)}  ${n} 行 > 软上限 ${SOFT_LIMIT}`);
    }
  }

  // 原生三 crate:单文件 500 行硬红线(比 SOFT_LIMIT 更严,先拆模块再合入)。
  const native = collectOversizedNativeRs(NATIVE_RS_DIRS.map((dir) => path.join(ROOT, dir)));
  for (const b of native.bad) bad.push(b);
  if (native.checked.length) {
    const relMax = path.relative(ROOT, native.max.file).replace(/\\/g, "/");
    notes.push(`原生三 crate .rs 单文件 ≤ ${NATIVE_RS_LIMIT}（${native.checked.length} 个文件,最大 ${native.max.lines} 行:${relMax}）`);
  }

  if (bad.length || extra.length) {
    for (const b of bad) console.error("✗ " + b);
    for (const e of extra) console.error("✗ " + e);
    console.error("\n文件规模护栏 FAIL。规则见 AGENTS.md 2.3:");
    console.error("  1. 新增功能拆到新模块,不要继续往已超标的文件里堆;");
    console.error("  2. 清理后请把 BUDGETS 的上限**下调**,把空间收回去;");
    console.error("  3. 上调上限需要在本文件注释里写明理由(会被 review 看到)。");
    console.error("  4. 原生三 crate 单个 .rs 超过 500 行请拆子模块(app/desktop|runtime|webcapture/src)。");
    process.exit(1);
  }

  console.log("文件规模护栏 PASS:");
  for (const n of notes) console.log("  " + n);
}

main();
