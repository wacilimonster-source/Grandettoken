/* 底栏本地服务状态:图标形状 + 颜色表示状态,悬停/聚焦显示详情,点击进入设置。 */
(() => {
  "use strict";
  const buttons = {
    commander: document.getElementById("svcCommander"),
    gateway: document.getElementById("svcGateway"),
  };
  const live = document.getElementById("svcLive");
  const tip = document.getElementById("svcTip");
  const tipTitle = document.getElementById("svcTipTitle");
  const tipMeta = document.getElementById("svcTipMeta");
  const COMMANDER_STATES = {
    stopped: ["off", "已停止", "在设置页启动"],
    starting: ["warn", "正在启动", ""],
    preparing: ["warn", "正在安装依赖", "首次下载可能需要几分钟"],
    connecting: ["warn", "正在连接", ""],
    pairing: ["warn", "等待设备验证", "在设置页获取配对码"],
    online: ["ok", "设备已在线", ""],
    reconnecting: ["warn", "正在重连", "网络恢复后自动重连"],
    needsNode: ["bad", "缺少 Node.js", "需要 Node.js 22.12 或更高版本"],
    failed: ["bad", "运行失败", "进入设置查看原因"],
    unavailable: ["unknown", "状态读取失败", "可稍后重试或进入设置查看"],
  };
  const GATEWAY_STATES = {
    running: ["ok", "运行中", ""],
    stopped: ["off", "已停止", ""],
    failed: ["bad", "启动失败", "进入设置查看原因"],
    unknown: ["unknown", "状态读取失败", "可稍后重试或进入设置查看"],
  };
  const ICONS = {
    ok: "#i-power",
    off: "#i-power-off",
    warn: "#i-refresh",
    bad: "#i-alert",
    unknown: "#i-info",
  };
  const details = {
    commander: { title: "Gemini 本机代理", meta: "正在读取状态" },
    gateway: { title: "本地模型网关", meta: "正在读取状态" },
  };
  const POLL_ACTIVE_MS = 3000;
  const POLL_STEADY_MS = 30000;
  const TRANSITIONAL = new Set(["starting", "preparing", "connecting", "pairing", "reconnecting"]);
  let pollMs = POLL_ACTIVE_MS;
  let timer = 0;
  let generation = 0;
  let visible = false;
  let windowVisible = true;
  let visibilityReady = false;
  let failures = 0;
  let signature = "";
  let tipFor = null;

  function paint(service, fullName, tone, stateText, meta) {
    const button = buttons[service];
    if (!button) return;
    if (button.dataset.tone !== tone) button.dataset.tone = tone;
    const icon = button.querySelector(".svc-ico use");
    const href = ICONS[tone];
    if (icon && icon.getAttribute("href") !== href) icon.setAttribute("href", href);
    const label = `${fullName}：${stateText}，点击打开设置`;
    if (button.getAttribute("aria-label") !== label) button.setAttribute("aria-label", label);
    details[service] = { title: fullName, meta: meta ? `${stateText} · ${meta}` : stateText };
    if (tipFor === service && tip && !tip.hidden) {
      tipTitle.textContent = details[service].title;
      tipMeta.textContent = details[service].meta;
      tipMeta.hidden = false;
      placeTip(button);
    }
  }

  function gatewayState(status) {
    if (!status || status.unavailable) return GATEWAY_STATES.unknown;
    if (status.running) return GATEWAY_STATES.running;
    if (status.startupError) return GATEWAY_STATES.failed;
    return GATEWAY_STATES.stopped;
  }

  function render(snapshot) {
    const commander = COMMANDER_STATES[snapshot?.commander?.phase] || COMMANDER_STATES.unavailable;
    const gatewayStatus = snapshot?.gateway;
    const gateway = gatewayState(gatewayStatus);
    const port = Number(gatewayStatus?.port);
    const portText = Number.isInteger(port) && port > 0
      ? (gatewayStatus?.running ? `127.0.0.1:${port}` : `配置端口 ${port}`)
      : "";
    paint("commander", "Gemini 本机代理", commander[0], commander[1], commander[2]);
    paint("gateway", "本地模型网关", gateway[0], gateway[1], gateway[2] || portText);
    const next = `${commander[0]}/${commander[1]}|${gateway[0]}/${gateway[1]}`;
    // 首次读取不播报;只有状态变化才进 live region,避免每 3 秒重复读屏。
    if (signature && signature !== next && live) {
      live.textContent = `Gemini 本机代理${commander[1]}，本地模型网关${gateway[1]}`;
    }
    signature = next;
  }

  function placeTip(button) {
    if (!tip) return;
    const rect = button.getBoundingClientRect();
    const width = tip.offsetWidth;
    const height = tip.offsetHeight;
    const left = Math.min(
      Math.max(8, window.innerWidth - width - 8),
      Math.max(8, rect.left + rect.width / 2 - width / 2)
    );
    const top = Math.max(8, rect.top - height - 8);
    tip.style.left = `${Math.round(left)}px`;
    tip.style.top = `${Math.round(top)}px`;
  }

  function showTip(service) {
    const button = buttons[service];
    const detail = details[service];
    if (!button || !detail || !tip) return;
    tipTitle.textContent = detail.title;
    tipMeta.textContent = detail.meta;
    tipMeta.hidden = !detail.meta;
    tip.hidden = false;
    placeTip(button);
    tipFor = service;
    button.setAttribute("aria-describedby", "svcTip");
  }

  function hideTip() {
    if (!tip) return;
    tip.hidden = true;
    if (tipFor && buttons[tipFor]) buttons[tipFor].removeAttribute("aria-describedby");
    tipFor = null;
  }

  function schedule() {
    clearTimeout(timer);
    if (!visible) return;
    timer = setTimeout(refresh, pollMs);
  }

  async function refresh() {
    const id = ++generation;
    clearTimeout(timer);
    try {
      const snapshot = await window.GT_API.services.status();
      if (id !== generation) return;
      failures = 0;
      pollMs = TRANSITIONAL.has(snapshot?.commander?.phase) ? POLL_ACTIVE_MS : POLL_STEADY_MS;
      render(snapshot);
    } catch {
      /* silent: 底栏状态是只读提示，读取失败降级为「状态未知」，不打断用户 */
      if (id !== generation) return;
      failures++;
      pollMs = POLL_STEADY_MS;
      if (failures >= 2 || !signature) {
        render({ commander: { phase: "unavailable" }, gateway: { unavailable: true } });
      }
    } finally {
      if (id === generation) schedule();
    }
  }

  function syncVisibility() {
    if (!visibilityReady) return;
    const next = document.body.classList.contains("form-panel")
      && !document.body.classList.contains("docked")
      && windowVisible
      && !document.hidden;
    if (next === visible) return;
    visible = next;
    if (!visible) {
      ++generation;
      clearTimeout(timer);
      hideTip();
      return;
    }
    refresh();
  }

  function openService(tab) {
    if (typeof window.openManage !== "function" || typeof window.showTab !== "function") return;
    if (!document.body.classList.contains("view-manage")) window.openManage();
    window.showTab(tab);
  }

  for (const [service, button] of Object.entries(buttons)) {
    if (!button) continue;
    button.addEventListener("mouseenter", () => showTip(service));
    button.addEventListener("mouseleave", hideTip);
    button.addEventListener("focus", () => showTip(service));
    button.addEventListener("blur", hideTip);
    button.addEventListener("click", () => {
      hideTip();
      openService(service);
    });
  }
  if (typeof MutationObserver === "function") {
    new MutationObserver(syncVisibility).observe(document.body, { attributes: true, attributeFilter: ["class"] });
  }
  document.addEventListener("visibilitychange", () => { syncVisibility(); if (document.hidden) hideTip(); });
  window.addEventListener("focus", () => { if (visible) refresh(); });
  window.addEventListener("resize", hideTip);
  window.addEventListener("scroll", hideTip, true);
  if (typeof listen === "function") {
    listen("window-hidden", () => { windowVisible = false; finishVisibilityInit(); }).catch(() => {
      /* silent: 窗口显隐事件订阅失败时仍按 document.visibilityState 轮询 */
    });
    listen("window-shown", () => { windowVisible = true; finishVisibilityInit(); }).catch(() => {
      /* silent: 窗口显隐事件订阅失败时仍按 document.visibilityState 轮询 */
    });
    listen("service-status-changed", () => { if (visible) refresh(); }).catch(() => {
      /* silent: 推送订阅失败时由低频兜底轮询同步 */
    });
  }
  window.GT_SERVICES = { refresh };
  function finishVisibilityInit() {
    visibilityReady = true;
    syncVisibility();
  }
  if (typeof appWindow !== "undefined" && typeof appWindow.isVisible === "function") {
    appWindow.isVisible()
      .then((isVisible) => { if (!visibilityReady) windowVisible = isVisible !== false; })
      .catch(() => { /* silent: 读不到窗口可见性时沿用显隐事件与 document.hidden */ })
      .finally(finishVisibilityInit);
  } else {
    finishVisibilityInit();
  }
})();
