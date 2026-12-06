// Embedded in the executable. Wait for Windows job ownership before spawning npm.
// Dependencies are installed once into the working directory (set by commander.rs)
// so later launches start the CLI directly instead of re-resolving through npx,
// which re-fetched the registry manifest on every start and kept the UI stuck on
// "正在准备代理依赖" for tens of seconds even with a warm cache.
const { spawn } = require("node:child_process");
const fs = require("node:fs");
const path = require("node:path");
const PKG = "@wonderwhy-er/desktop-commander";
const VERSION = "0.3.4";
// Watchdog for the first-time download: a hung install must fail loudly with a
// reason, not leave the UI on "准备依赖" forever (silent-failure discipline).
const INSTALL_TIMEOUT_MS = 5 * 60 * 1000;
process.stdin.once("data", () => {
  process.stdin.destroy();
  const [major, minor] = process.versions.node.split(".").map(Number);
  if (major < 22 || (major === 22 && minor < 12)) {
    console.error("DC_NODE_TOO_OLD");
    process.exit(1);
  }
  const pkgDir = path.join("node_modules", ...PKG.split("/"));
  const ready = () => {
    try {
      const manifest = JSON.parse(fs.readFileSync(path.join(pkgDir, "package.json"), "utf8"));
      return manifest.version === VERSION && fs.existsSync(path.join(pkgDir, "dist", "index.js"));
    } catch {
      return false;
    }
  };
  const run = () => {
    const child = spawn(process.execPath, [path.join(pkgDir, "dist", "index.js"), "remote"], {
      windowsHide: true, stdio: ["ignore", "inherit", "inherit"],
    });
    child.on("error", () => { console.error("DC_NPM_FAILED"); process.exitCode = 1; });
    child.on("exit", code => { process.exitCode = code ?? 1; });
  };
  if (ready()) { run(); return; }
  console.log("DC_PREPARING");
  // npm (Node 22+ bundles npm 9-11) installs NOTHING and exits 0 when the working
  // directory has no package.json, so seed a minimal manifest before installing.
  const manifest = path.join(process.cwd(), "package.json");
  if (!fs.existsSync(manifest)) {
    fs.writeFileSync(manifest, JSON.stringify({ name: "grandettoken-commander", private: true }) + "\n");
  }
  const npmCli = path.join(path.dirname(process.execPath), "node_modules", "npm", "bin", "npm-cli.js");
  if (!fs.existsSync(npmCli)) {
    console.error("DC_NPM_MISSING");
    process.exit(1);
  }
  const install = spawn(process.execPath, [npmCli, "install", "--no-audit", "--no-fund",
    "--loglevel=error", "--no-save", `${PKG}@${VERSION}`], {
    windowsHide: true, stdio: ["ignore", "inherit", "inherit"],
  });
  const watchdog = setTimeout(() => {
    console.error("DC_PREPARE_TIMEOUT");
    install.kill();
    process.exit(1);
  }, INSTALL_TIMEOUT_MS);
  install.on("error", () => { clearTimeout(watchdog); console.error("DC_NPM_FAILED"); process.exit(1); });
  install.on("exit", (code) => {
    clearTimeout(watchdog);
    // npm exiting 0 does not mean the tree is usable; only the ready() probe does.
    if (code === 0 && ready()) { run(); return; }
    console.error("DC_NPM_FAILED");
    process.exit(1);
  });
});
