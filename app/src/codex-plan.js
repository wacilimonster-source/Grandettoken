/* Codex 套餐档位只认 wham/usage 的 plan_type(后端写进 extra)。
 * 免费版没有周额度、5 小时窗和重置卡,卡片要按单一月窗展示。 */
(() => {
  function raw(c) {
    if (!c || c.id !== "codex") return "";
    const row = (c.extra || []).find(([key]) => key === "套餐");
    return row && row[1] ? String(row[1]).trim() : "";
  }
  function isFree(c) {
    return /^free(?:$|[ _-])/i.test(raw(c));
  }
  function label(c) {
    const plan = raw(c);
    return plan && isFree(c) ? "免费版" : plan;
  }
  let resetPromise = null;
  function loadResetUI(onReady) {
    if (window.CodexResetUI) {
      if (typeof onReady === "function") onReady();
      return Promise.resolve(window.CodexResetUI);
    }
    if (!resetPromise) {
      resetPromise = new Promise((resolve) => {
        if (!document.head || typeof document.createElement !== "function") { resolve(null); return; }
        if (!document.querySelector('link[href="codex-reset.css"]')) {
          const link = document.createElement("link");
          link.rel = "stylesheet";
          link.href = "codex-reset.css";
          document.head.appendChild(link);
        }
        const script = document.createElement("script");
        script.src = "codex-reset.js";
        script.onload = () => resolve(window.CodexResetUI || null);
        script.onerror = () => { resetPromise = null; resolve(null); };
        document.head.appendChild(script);
      });
    }
    if (typeof onReady === "function") resetPromise.then((ui) => { if (ui) onReady(); });
    return resetPromise;
  }
  window.CodexPlan = { raw, isFree, label, loadResetUI };
})();
