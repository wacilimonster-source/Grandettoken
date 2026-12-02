(() => {
  "use strict";
  const element = (name) => document.getElementById(`commander${name}`);
  const box = element("Box");
  const status = element("State");
  const toggle = element("Toggle");
  const verify = element("Verify");
  const autostart = document.getElementById("cfgCommanderAutostart");
  const { commander: api, desktop } = window.GT_API;
  const states = {
    checking: ["正在读取代理状态"],
    unavailable: ["暂时无法读取代理状态", "可重新读取状态。", "warn"],
    stopped: ["代理未启动", "首次使用需要在浏览器验证这台电脑。"],
    launching: ["正在启动代理"],
    stopping: ["正在停止代理"],
    starting: ["正在启动代理", "正在检查运行环境。"],
    preparing: ["正在安装代理依赖", "首次下载可能需要几分钟。"],
    connecting: ["正在连接设备", "正在连接 Desktop Commander。"],
    pairing: ["等待设备验证", "在验证页登录 Desktop Commander，核对两边的配对码后确认。", "warn"],
    online: ["设备已在线", "代理在面板隐藏或进入托盘后继续运行。", "ok"],
    reconnecting: ["正在重连", "请检查网络，代理会自动尝试恢复连接。", "warn"],
    needsNode: ["需要 Node.js", "请安装 Node.js 22.12 或更新版本（含 npm），然后重新打开 Grandettoken。", "warn"],
    failed: ["代理运行失败", "检查网络后重试。", "bad"],
  };
  const retryLabels = { unavailable: "重新读取状态", failed: "重试", needsNode: "重试" };
  let info, operation, timer;
  let generation = 0;
  let inView = false;
  let visible = false;

  function setText(target, value) {
    if (target.textContent !== value) target.textContent = value;
  }
  function render() {
    const phase = operation || info?.phase || "checking";
    const [title, hint = "", tone = "off"] = states[phase] || states.unavailable;
    const { active, code = "", hasVerificationUrl } = info || {};
    const pairing = phase === "pairing";
    const canVerify = pairing && !!code && hasVerificationUrl;
    const online = phase === "online";
    const needsNode = phase === "needsNode";
    const focused = document.activeElement;
    setText(status, title);
    let description = hint;
    if (phase === "failed" && info.status) description = info.status;
    if (pairing && !canVerify) description = "正在获取配对码和验证地址。";
    setText(element("Hint"), description);
    element("Connection").dataset.tone = tone;
    const elapsed = element("Elapsed");
    elapsed.hidden = phase !== "preparing";
    setText(elapsed, elapsed.hidden ? "" : `已等待 ${info.elapsed} 秒`);
    element("Pair").hidden = !(pairing && code);
    setText(element("Code"), pairing ? code : "");
    verify.hidden = !pairing;
    verify.disabled = !canVerify;
    element("Gemini").hidden = !online;
    element("Guide").hidden = !online;
    element("Node").hidden = !needsNode;
    setText(element("Log"), info?.logs?.join("\n") || "暂无运行记录");
    const operationLabel = operation === "launching" ? "启动中…" : operation === "stopping" ? "停止中…" : "";
    setText(toggle, operationLabel || (active ? "停止代理" : retryLabels[phase] || "启动代理"));
    toggle.classList.toggle("p", !online && !pairing && !needsNode && !active);
    toggle.disabled = !!operation || !info;
    if (visible && box.contains(focused) && focused.closest("[hidden]")) status.focus({ preventScroll: true });
  }

  const TRANSITIONAL = new Set(["starting", "preparing", "connecting", "pairing", "reconnecting"]);
  async function refresh() {
    if (!visible || operation) return;
    const id = ++generation;
    clearTimeout(timer);
    let next;
    try { next = await api.status(); }
    catch { next = { phase: "unavailable" }; }
    if (id !== generation) return;
    info = next;
    render();
    timer = setTimeout(refresh, TRANSITIONAL.has(next?.phase) ? 1500 : 10000);
  }
  function syncVisibility() {
    const next = inView && !document.hidden;
    if (next === visible) return;
    visible = next;
    if (visible) { refresh(); return; }
    ++generation;
    clearTimeout(timer);
    info = null;
    render();
  }
  toggle.onclick = async () => {
    if (!visible || !info || operation) return;
    if (info.phase === "unavailable") { await refresh(); return; }
    const stop = info.active;
    operation = stop ? "stopping" : "launching";
    ++generation;
    clearTimeout(timer);
    render();
    try { await (stop ? api.stop() : api.start()); }
    catch (err) { window.showToast(`${stop ? "停止" : "启动"}代理失败。${err}`, true); }
    finally {
      operation = null;
      await refresh();
    }
  };

  verify.onclick = () => api.verify().catch(() => window.showToast("打开验证页失败，请重试。", true));
  for (const button of box.querySelectorAll("[data-commander-url]")) {
    button.onclick = () => desktop.openUrl({ url: button.dataset.commanderUrl })
      .catch(() => window.showToast("打开浏览器失败，请重试。", true));
  }
  element("Copy").onclick = async () => {
    try {
      await desktop.copyText({ text: element("Address").textContent.trim() });
      window.showToast("已复制服务器地址");
    } catch {
      window.showToast("复制失败，可选中服务器地址手动复制。", true);
    }
  };
  autostart.onclick = async () => {
    if (!CFG || autostart.disabled) return;
    const previous = CFG.commanderAutostart;
    const next = previous === false;
    autostart.disabled = true;
    CFG.commanderAutostart = next;
    setSwitch(autostart.id, next);
    if (!await saveCfg()) {
      CFG.commanderAutostart = previous;
      setSwitch(autostart.id, previous !== false);
    }
    autostart.disabled = false;
  };

  new IntersectionObserver(([entry]) => {
    inView = entry.isIntersecting;
    syncVisibility();
  }).observe(box);
  document.addEventListener("visibilitychange", syncVisibility);
})();
