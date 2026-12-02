// 底栏「优惠 / 代理 / 网关」单行状态:CDP 连真机,断言图标、悬停详情、点击跳转与无溢出。
// 只读 + 切换设置页,不写配置、不改渠道。
const PORT = Number(process.argv[2] || process.env.CDP_PORT || 9222);
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

(async () => {
  const targets = await (await fetch(`http://127.0.0.1:${PORT}/json`)).json();
  const t = targets.filter((x) => x.type === "page")
    .find((x) => /tauri|grandettoken|tokenscope/i.test(`${x.title || ""} ${x.url || ""}`));
  if (!t) { console.error("no app page"); process.exit(1); }

  const ws = new WebSocket(t.webSocketDebuggerUrl);
  await new Promise((res, rej) => {
    ws.addEventListener("open", res);
    ws.addEventListener("error", () => rej(new Error("ws error")));
  });
  let id = 0;
  const pending = new Map();
  ws.addEventListener("message", (ev) => {
    const m = JSON.parse(ev.data);
    const cb = pending.get(m.id);
    if (cb) { pending.delete(m.id); cb(m); }
  });
  const evalJs = (expression, awaitPromise = false) => new Promise((res, rej) => {
    const i = ++id;
    pending.set(i, (m) => {
      const ex = m.result && m.result.exceptionDetails;
      if (ex) rej(new Error(String((ex.exception && ex.exception.description) || ex.text).split("\n")[0]));
      else res(m.result.result.value);
    });
    ws.send(JSON.stringify({ id: i, method: "Runtime.evaluate",
      params: { expression, awaitPromise, returnByValue: true } }));
  });

  let fails = 0;
  const check = (name, ok, detail) => {
    console.log(`  ${ok ? "PASS" : "FAIL"}  ${name}${detail ? "  · " + detail : ""}`);
    if (!ok) fails++;
  };

  try {
    for (let i = 0; i < 40; i++) {
      if (await evalJs("!!document.getElementById('svcCommander')")) break;
      await sleep(250);
    }
    // 缩略布局把底栏压到 40px;本脚本验的是单行底栏本身,先切回单列。
    await evalJs(`(async()=>{CFG.panelLayout='single';window.PanelLayoutUI.update('single');render({});})()`, true);
    await sleep(300);

    const base = JSON.parse(await evalJs(`JSON.stringify({
      promo: document.getElementById("promoEntry").textContent,
      labels: [...document.querySelectorAll(".foot .svc .svc-name")].map((x) => x.textContent),
      tones: [...document.querySelectorAll(".foot .svc")].map((x) => x.dataset.tone),
      icons: [...document.querySelectorAll(".foot .svc use")].map((x) => x.getAttribute("href")),
      aria: [...document.querySelectorAll(".foot .svc")].map((x) => x.getAttribute("aria-label")),
      oldStrip: !!document.getElementById("footStatus"),
      overflow: document.querySelector(".foot").scrollWidth - document.querySelector(".foot").clientWidth,
      footH: document.querySelector(".foot").getBoundingClientRect().height,
      svcH: document.getElementById("svcCommander").getBoundingClientRect().height,
      u: parseFloat(getComputedStyle(document.documentElement).getPropertyValue("--u")) || 1
    })`));
    const known = new Set(["#i-power", "#i-power-off", "#i-refresh", "#i-alert", "#i-info"]);
    check("底栏单行保留优惠入口且不加高", !base.oldStrip && base.promo.startsWith("优惠") &&
      Math.abs(base.footH - 44 * base.u) < 0.5 && Math.abs(base.svcH - 26 * base.u) < 0.5, JSON.stringify(base));
    check("代理/网关标签、状态图标与读屏文案齐全", base.labels.join("/") === "代理/网关" &&
      base.icons.every((x) => known.has(x)) && base.tones.every(Boolean) &&
      base.aria.every((x) => x.includes("点击打开设置")), JSON.stringify(base));
    check("底栏服务入口无横向溢出", base.overflow <= 0, JSON.stringify(base));

    const hover = JSON.parse(await evalJs(`(() => {
      const b = document.getElementById("svcCommander");
      b.dispatchEvent(new MouseEvent("mouseenter"));
      return JSON.stringify({
        hidden: document.getElementById("svcTip").hidden,
        title: document.getElementById("svcTipTitle").textContent,
        meta: document.getElementById("svcTipMeta").textContent,
        hint: document.querySelector(".svc-tip-hint").textContent
      });
    })()`));
    check("移入代理显示详情浮层", !hover.hidden && hover.title === "Gemini 本机代理" &&
      hover.meta.length > 0 && hover.hint === "点击打开设置", JSON.stringify(hover));
    await evalJs(`document.getElementById("svcCommander").dispatchEvent(new MouseEvent("mouseleave"))`);
    check("移出后详情浮层收起", await evalJs("document.getElementById('svcTip').hidden"));

    const focus = JSON.parse(await evalJs(`(() => {
      const b = document.getElementById("svcGateway");
      b.focus({ preventScroll: true });
      // CDP 启动的后台窗口不一定派发原生 focus 事件；显式补一次以验证键盘路径。
      b.dispatchEvent(new FocusEvent("focus"));
      return JSON.stringify({
        hidden: document.getElementById("svcTip").hidden,
        meta: document.getElementById("svcTipMeta").textContent
      });
    })()`));
    check("聚焦网关显示端口或配置详情", !focus.hidden &&
      (focus.meta.includes("127.0.0.1") || focus.meta.includes("配置端口")), JSON.stringify(focus));
    await evalJs(`document.getElementById("svcGateway").blur()`);

    await evalJs(`document.getElementById("svcCommander").click()`);
    await sleep(400);
    const nav = JSON.parse(await evalJs(`JSON.stringify({
      manage: document.body.classList.contains("view-manage"),
      tab: document.querySelector("#mTabs button.on")?.dataset.p || "",
      box: document.getElementById("commanderBox").classList.contains("on")
    })`));
    check("点击代理进入 Gemini 本机代理设置页", nav.manage && nav.tab === "commander" && nav.box, JSON.stringify(nav));
    await evalJs(`window.closeManage(false)`);
  } catch (e) {
    console.error("verify failed:", e.message || e);
    fails++;
  } finally {
    try { ws.close(); } catch {}
    console.log(fails ? `\n${fails} FAILED` : "\nALL PASS");
    process.exit(fails ? 1 : 0);
  }
})().catch((e) => { console.error("verify failed:", e.message || e); process.exit(1); });
