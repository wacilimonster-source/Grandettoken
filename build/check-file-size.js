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
const BUDGETS = {};
const GROUP_BUDGETS = [];

// 不参与通用扫描的路径:构建产物、依赖、测试夹具（Android 业务源码由 ANDROID_KT_DIRS 单独按 500 行红线扫描）
const SKIP_DIRS = new Set(["node_modules", "target", "build", "dist", ".git", "docs", "android"]);

// 原生三 crate 与 Android 主源码均按单文件 500 行硬红线拆模块;构建产物目录由 SKIP_DIRS 排除。
const NATIVE_RS_LIMIT = 500;
const NATIVE_RS_DIRS = ["app/desktop/src", "app/runtime/src", "app/webcapture/src"];
const ANDROID_KT_LIMIT = 500;
const ANDROID_KT_DIRS = ["android/app/src/main/java"];

function countLines(file) {
  const s = fs.readFileSync(file, "utf8");
  // 与 wc -l 对齐:数换行符,不把文件末尾的空行算成一行
  return s.split("\n").length - (s.endsWith("\n") ? 1 : 0);
}

function walk(dir, out, extRe = /\.(js|rs|html|css)$/) {
  for (const name of fs.readdirSync(dir)) {
    const p = path.join(dir, name);
    const st = fs.statSync(p);
    if (st.isDirectory()) {
      if (SKIP_DIRS.has(name)) continue;
      walk(p, out, extRe);
    } else if (extRe.test(name)) {
      out.push(p);
    }
  }
  return out;
}

function groupFiles(dir, pattern) {
  return walk(dir, []).filter(file => pattern.test(path.basename(file)));
}

/**
 * 逐目录收集指定后缀源码并判定单文件行数（原生 Rust 与 Android Kotlin 共用）。
 */
function collectOversizedByExt(absDirs, ext, limit, label) {
  const checked = [];
  const bad = [];
  let max = { file: "", lines: 0 };
  const extRe = new RegExp(`\\${ext}$`);
  for (const absDir of absDirs) {
    if (!fs.existsSync(absDir)) continue;
    const files = walk(absDir, [], extRe);
    if (!files.length) {
      bad.push(`${path.relative(ROOT, absDir)}  ${label}目录下没有任何 ${ext} 文件 —— 路径是否写错?`);
      continue;
    }
    for (const file of files) {
      const n = countLines(file);
      checked.push(file);
      if (n > max.lines) max = { file, lines: n };
      if (n > limit) {
        bad.push(`${path.relative(ROOT, file)}  ${n} 行 > ${label}单文件红线 ${limit}`);
      }
    }
  }
  return { checked, bad, max };
}

function collectOversizedNativeRs(absDirs) {
  return collectOversizedByExt(absDirs, ".rs", NATIVE_RS_LIMIT, "原生");
}

function collectOversizedAndroidKt(absDirs) {
  return collectOversizedByExt(absDirs, ".kt", ANDROID_KT_LIMIT, "Android");
}

function selfTest() {
  const probeDir = path.join(ROOT, "build", "tmp");
  fs.mkdirSync(probeDir, { recursive: true });
  const tmp = path.join(probeDir, "__size_probe__.rs");
  const cases = [
    { name: "超软上限文件被判红", lines: SOFT_LIMIT + 1, budget: SOFT_LIMIT, wantBad: true },
    { name: "正好等于软上限不判红", lines: SOFT_LIMIT, budget: SOFT_LIMIT, wantBad: false },
    { name: "低于软上限不判红", lines: 100, budget: SOFT_LIMIT, wantBad: false },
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
    const overKt = path.join(nativeProbe, "Over.kt");
    const exactKt = path.join(nativeProbe, "Exact.kt");
    fs.writeFileSync(exactKt, "// x\n".repeat(ANDROID_KT_LIMIT), "utf8");
    fs.writeFileSync(overKt, "// x\n".repeat(ANDROID_KT_LIMIT + 1), "utf8");
    const ktGot = collectOversizedAndroidKt([nativeProbe]);
    if (!ktGot.bad.some((line) => line.includes("Over.kt")) || ktGot.bad.some((line) => line.includes("Exact.kt"))) {
      console.error("  ✗ Android .kt 单文件红线判定异常");
      fail++;
    } else {
      console.log("  ✓ Android .kt 超过 500 行判红、等于 500 行放行");
    }
  } finally {
    fs.rmSync(nativeProbe, { recursive: true, force: true });
  }
  try { fs.unlinkSync(tmp); } catch {}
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
  for (const dir of ["app/core/src"]) {
    const abs = path.join(ROOT, dir);
    if (!fs.existsSync(abs)) continue;
    for (const f of walk(abs, [])) {
      if (known.has(f)) continue;
      const n = countLines(f);
      if (n > SOFT_LIMIT) extra.push(`${path.relative(ROOT, f)}  ${n} 行 > 软上限 ${SOFT_LIMIT}`);
    }
  }

  // 原生三 crate 与 Android 主源码:单文件 500 行硬红线(先拆模块再合入)。
  const native = collectOversizedNativeRs(NATIVE_RS_DIRS.map((dir) => path.join(ROOT, dir)));
  for (const b of native.bad) bad.push(b);
  if (native.checked.length) {
    const relMax = path.relative(ROOT, native.max.file).replace(/\\/g, "/");
    notes.push(`原生三 crate .rs 单文件 ≤ ${NATIVE_RS_LIMIT}（${native.checked.length} 个文件,最大 ${native.max.lines} 行:${relMax}）`);
  }
  const androidKt = collectOversizedAndroidKt(ANDROID_KT_DIRS.map((dir) => path.join(ROOT, dir)));
  for (const b of androidKt.bad) bad.push(b);
  if (androidKt.checked.length) {
    const relMax = path.relative(ROOT, androidKt.max.file).replace(/\\/g, "/");
    notes.push(`Android .kt 单文件 ≤ ${ANDROID_KT_LIMIT}（${androidKt.checked.length} 个文件,最大 ${androidKt.max.lines} 行:${relMax}）`);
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
