/* 本地网关的用量账本、客户端接入与请求脱敏。 */
(() => {
  const DEFAULT_MASKING = Object.freeze({
    enabled: false,
    sticky: true,
    maskApiKeys: true,
    maskEmails: true,
    maskPrivateKeys: true,
    maskPasswords: true,
    customPatterns: [],
  });

  const state = {
    usageDays: 7,
    usageSummary: null,
    usageError: null,
    usageLoading: false,
    usageTicket: 0,
    clientsData: null,
    drift: [],
    clientsError: null,
    clientsLoading: false,
    clientsTicket: 0,
    preview: null,
    previewTicket: 0,
    reports: [],
    latestGw: null,
  };

  let lastHelpers = null;

  function escHtml(v) {
    if (lastHelpers?.esc) return lastHelpers.esc(v);
    return String(v ?? "").replace(/[&<>"']/g, (c) => ({
      "&": "&amp;",
      "<": "&lt;",
      ">": "&gt;",
      '"': "&quot;",
      "'": "&#39;",
    }[c]));
  }

  function notify(msg, isErr) {
    if (lastHelpers?.notify) lastHelpers.notify(msg, isErr);
    else if (typeof showToast === "function") showToast(msg, !!isErr);
  }

  function fmtTok(n) {
    if (n === null || n === undefined) return "—";
    if (n >= 1_000_000) return (n / 1_000_000).toFixed(2) + "M";
    if (n >= 1_000) return (n / 1_000).toFixed(1) + "K";
    return String(n);
  }

  function fmtTs(ts) {
    if (!ts) return "—";
    const d = new Date(ts * 1000);
    const pad = (x) => String(x).padStart(2, "0");
    return `${pad(d.getMonth() + 1)}-${pad(d.getDate())} ${pad(d.getHours())}:${pad(d.getMinutes())}`;
  }

  function normalizeMasking(raw) {
    return { ...DEFAULT_MASKING, ...(raw && typeof raw === "object" ? raw : {}) };
  }

  function renderUsagePane(box) {
    const pane = box.querySelector('[data-gw-pane="usage"]');
    if (!pane) return;
    const s = state.usageSummary;
    const hitPct = s?.cacheHitRate != null ? `${(s.cacheHitRate * 100).toFixed(1)}%` : "—";
    const costTxt = s?.estimatedCostCny != null ? `¥${Number(s.estimatedCostCny).toFixed(4)}` : "—";

    const byChannelRows = (s?.byChannel || []).map((c) => `<tr>
      <td>${escHtml(c.label || c.key)}</td>
      <td>${escHtml(c.requests)} (${escHtml(c.errors)}错)</td>
      <td>${escHtml(fmtTok(c.promptTokens))}</td>
      <td>${escHtml(fmtTok(c.cachedPromptTokens))}</td>
      <td>${escHtml(fmtTok(c.completionTokens))}</td>
      <td>${c.estimatedCostCny != null ? `¥${Number(c.estimatedCostCny).toFixed(4)}` : "—"}</td>
    </tr>`).join("");

    const byModelRows = (s?.byModel || []).map((m) => `<tr>
      <td><code>${escHtml(m.key)}</code></td>
      <td>${escHtml(m.requests)}</td>
      <td>${escHtml(fmtTok(m.cachedPromptTokens))} / ${escHtml(fmtTok(m.promptTokens))}</td>
      <td>${escHtml(fmtTok(m.reasoningTokens))}</td>
      <td>${m.estimatedCostCny != null ? `¥${Number(m.estimatedCostCny).toFixed(4)}` : "—"}</td>
    </tr>`).join("");

    const recentRows = (s?.recent || []).slice(0, 15).map((r) => `<tr>
      <td>${escHtml(fmtTs(r.ts))}</td>
      <td><code>${escHtml(r.model)}</code></td>
      <td>${escHtml(r.channelAlias)}</td>
      <td>${r.agent ? escHtml(r.agent) : "—"}</td>
      <td><span class="gw-badge ${r.status >= 400 ? "is-err" : ""}">${escHtml(r.status)}</span></td>
      <td>${escHtml(r.latencyMs)}ms${r.firstByteMs != null ? ` / ${escHtml(r.firstByteMs)}ms` : ""}</td>
      <td>${escHtml(fmtTok(r.cachedPromptTokens))}/${escHtml(fmtTok(r.promptTokens))}/${escHtml(fmtTok(r.completionTokens))}</td>
      <td>${r.maskedCount > 0 ? `脱敏 ${escHtml(r.maskedCount)}` : "—"}</td>
    </tr>`).join("");

    pane.innerHTML = `
      <section class="gw-card-box">
        <div class="gw-section-head">
          <b>网关用量与缓存账本（仅元数据，保留 90 天）</b>
          <div class="gw-channel-actions">
            ${[1, 7, 30].map((d) => `<button type="button" class="btn ${state.usageDays === d ? "p" : ""}" data-gw-adv="usage-days" data-days="${d}">${d}天</button>`).join("")}
            <button type="button" class="btn" data-gw-adv="refresh-usage">刷新</button>
            <button type="button" class="btn bad" data-gw-adv="clear-usage">清空</button>
          </div>
        </div>
        ${state.usageLoading && !s ? `<p class="gw-empty-note">正在读取 SQLite 台账…</p>` : ""}
        ${state.usageError ? `<p class="gw-error">读取账本失败：${escHtml(state.usageError)}</p>` : ""}
        ${s?.droppedRecords ? `<p class="gw-error">自启动或清空账本以来，队列未能写入 ${escHtml(s.droppedRecords)} 条记录</p>` : ""}
        ${s ? `
          <div class="gw-adv-kpi-grid">
            <div class="gw-adv-kpi"><span>请求总数</span><b>${escHtml(s.totalRequests)}</b><small>成功 ${escHtml(s.okRequests)} · 失败 ${escHtml(s.errorRequests)}</small></div>
            <div class="gw-adv-kpi"><span>缓存命中率</span><b>${escHtml(hitPct)}</b><small>命中 ${escHtml(fmtTok(s.cachedPromptTokens))} / 写 ${escHtml(fmtTok(s.cacheCreationTokens))}</small></div>
            <div class="gw-adv-kpi"><span>首字 TTFT (P50/P95)</span><b>${s.ttftP50Ms ?? "—"} / ${s.ttftP95Ms ?? "—"} ms</b><small>总输出 ${escHtml(fmtTok(s.completionTokens))} · 思考 ${escHtml(fmtTok(s.reasoningTokens))}</small></div>
            <div class="gw-adv-kpi"><span>估算费用</span><b>${escHtml(costTxt)}</b><small>${s.pricedRequests > 0 ? `${escHtml(s.pricedRequests)} 条请求按 4SAPI 目录价估算` : "暂无可估价的请求"}</small></div>
          </div>
        ` : ""}
      </section>
      ${s ? `
        <section class="gw-card-box">
          <div class="gw-section-head"><b>按渠道统计</b></div>
          <div class="gw-adv-table-wrap"><table class="gw-adv-table"><thead><tr><th>渠道</th><th>请求</th><th>输入</th><th>缓存命中</th><th>输出</th><th>估算</th></tr></thead><tbody>${byChannelRows || `<tr><td colspan="6" class="gw-empty-note">暂无记录</td></tr>`}</tbody></table></div>
        </section>
        <section class="gw-card-box">
          <div class="gw-section-head"><b>按模型统计</b></div>
          <div class="gw-adv-table-wrap"><table class="gw-adv-table"><thead><tr><th>模型</th><th>请求</th><th>缓存 / 输入</th><th>思考 Token</th><th>估算</th></tr></thead><tbody>${byModelRows || `<tr><td colspan="5" class="gw-empty-note">暂无记录</td></tr>`}</tbody></table></div>
        </section>
        <section class="gw-card-box">
          <div class="gw-section-head"><b>最近请求流水（不含 Prompt/密钥正文）</b></div>
          <div class="gw-adv-table-wrap"><table class="gw-adv-table"><thead><tr><th>时间</th><th>模型</th><th>上游</th><th>Agent</th><th>状态</th><th>耗时/TTFT</th><th>缓存/输入/输出</th><th>标记</th></tr></thead><tbody>${recentRows || `<tr><td colspan="8" class="gw-empty-note">暂无记录</td></tr>`}</tbody></table></div>
        </section>
      ` : ""}`;
  }

  function renderClientResults(box) {
    const pane = box.querySelector("[data-gw-client-results]");
    if (!pane) return;
    const modelId = box.querySelector("#gwInjectTarget").value;
    if (state.preview && state.preview.modelId !== modelId) state.preview = null;
    const refresh = box.querySelector('[data-gw-adv="refresh-clients"]');
    refresh.disabled = state.clientsLoading;
    refresh.textContent = state.clientsLoading ? "检测中…" : "重新检测";
    const clients = state.clientsData?.clients || [];
    const logs = (state.clientsData?.log || []).slice(0, 6);

    const clientsHtml = clients.length
      ? clients.map((c) => {
          const gwModels = (c.models || []).filter((m) => m.source === "gateway");
          const groupAlias = (state.latestGw?.channels || [])
            .some((ch) => String(ch.alias || "").toLowerCase() === "group");
          const retired = groupAlias ? [] : gwModels.filter((m) => m.id.toLowerCase().startsWith("group/"));
          const active = gwModels.filter((m) => !retired.includes(m));
          return `<div class="gw-adv-client-row">
            <div class="gw-adv-client-info">
              <b>${escHtml(c.label)}</b>
              <span class="gw-badge ${c.installed ? "is-gemini" : ""}">${c.installed ? "已检测到" : "未检测到"}</span>
              ${c.running ? `<span class="gw-badge is-err">运行中（${escHtml(c.process)}）</span>` : ""}
              ${(state.drift || []).filter((d) => d.client === c.client).map((d) => `<span class="gw-badge is-err">配置被外部改写</span><small class="gw-adv-client-note">${escHtml(d.message)}（点「预览接入」后确认写入可修复）</small>`).join("")}
              ${active.length ? `<span class="gw-badge is-agent">已接入 ${escHtml(active.map((m) => m.id).join(", "))}</span>` : ""}
              ${retired.length ? `<small class="gw-adv-client-note">旧模型 ${escHtml(retired.map((m) => m.id).join(", "))} 已停用，请选择具体模型重新接入。</small>` : ""}
              ${c.note ? `<small class="gw-adv-client-note">${escHtml(c.note)}</small>` : ""}
            </div>
            <button type="button" class="btn" data-gw-adv="preview-inject" data-client="${escHtml(c.client)}" ${modelId && c.installed ? "" : "disabled"}>预览接入</button>
          </div>`;
        }).join("")
      : `<div class="gw-empty-note">${state.clientsLoading ? "正在检测本机客户端…" : state.clientsError ? `检测失败：${escHtml(state.clientsError)}` : "暂无客户端检测结果"}</div>`;

    const prev = state.preview;
    const prevHtml = prev
      ? `<div class="gw-adv-preview-box">
          <div class="gw-section-head">
            <b>接入写入预告：${escHtml(prev.client)} ← ${escHtml(prev.modelId)}</b>
            <button type="button" class="btn" data-gw-adv="close-preview">收起</button>
          </div>
          ${(prev.items || []).map((item) => `
            <div class="gw-adv-preview-item">
              <div><b>${escHtml(item.label)}</b> · ${escHtml(item.action)}</div>
              ${item.source ? `<small>它现在跑在：${escHtml(item.source)}</small>` : ""}
              ${item.files?.length ? `<small>目标文件：<code>${escHtml(item.files.join(", "))}</code></small>` : ""}
              ${item.runningWarning ? `<small class="gw-adv-client-note">${escHtml(item.runningWarning)} 仍可写入，点确认时会再问一次。</small>` : ""}
              ${item.blocked ? `<p class="gw-error">阻止写入：${escHtml(item.blocked)}</p>` : ""}
              ${(item.notes || []).map((n) => `<small class="gw-adv-client-note">${escHtml(n)}</small>`).join("")}
            </div>
          `).join("")}
          <div class="gw-adv-actions">
            <button type="button" class="btn p" data-gw-adv="apply-inject" ${prev.items.every((i) => i.blocked || !i.changed) ? "disabled" : ""}>确认写入</button>
            ${prev.items.some((i) => i.configured) ? `<button type="button" class="btn bad" data-gw-adv="remove-inject">取消写入（移除网关配置）</button>` : ""}
          </div>
        </div>`
      : "";

    const reportHtml = state.reports.length
      ? `<div class="gw-adv-report-box">${state.reports.map((r) => `
          <div class="${r.error ? "gw-error" : "gw-diag-row"}">
            <b>${escHtml(r.label)}</b>：${r.error ? escHtml(r.error) : `新增 ${r.added} / 更新 ${r.updated} / 移除 ${r.removed} · ${escHtml(r.effect)}`}
            ${r.backup ? `<small>（备份：${escHtml(r.backup)}）</small>` : ""}
            ${(r.notes || []).map((n) => `<small class="gw-adv-client-note">${escHtml(n)}</small>`).join("")}
          </div>`).join("")}</div>`
      : "";

    const logHtml = logs.length
      ? `<div class="gw-adv-log-list">${logs.map((r) => `<div class="gw-adv-log-row">
          <span>${escHtml(fmtTs(r.at))} · ${escHtml(r.label)} · <code>${escHtml(r.model)}</code></span>
          <button type="button" class="btn" data-gw-adv="rollback-inject" data-backup="${escHtml(r.backupPath)}" ${r.backupOk ? "" : "disabled"}>${r.backupOk ? "回滚备份" : "备份已清理"}</button>
        </div>`).join("")}</div>`
      : "";

    pane.innerHTML = `<div class="gw-adv-client-list">${clientsHtml}</div>${prevHtml}${reportHtml}${logHtml}`;
  }

  function renderMasking(box, gw) {
    const pane = box.querySelector("[data-gw-masking]");
    if (!pane) return;
    const masking = normalizeMasking(gw.masking);
    pane.innerHTML = `<summary>请求脱敏 <span>${masking.enabled ? "已开启" : "已关闭"}</span></summary>
        <p class="gw-footnote">用占位符替换发往上游的密钥、邮箱等信息，收到响应后还原。映射保存在内存中。</p>
        <div class="gw-adv-checks-col">
          <label class="gw-adv-check"><input type="checkbox" id="gwMaskEnabled" ${masking.enabled ? "checked" : ""}><span>启用请求前 Prompt 脱敏</span></label>
          <label class="gw-adv-check"><input type="checkbox" id="gwMaskSticky" ${masking.sticky ? "checked" : ""}><span>同会话复用占位符</span></label>
          <label class="gw-adv-check"><input type="checkbox" id="gwMaskKeys" ${masking.maskApiKeys ? "checked" : ""}><span>脱敏 API Key / Bearer Token</span></label>
          <label class="gw-adv-check"><input type="checkbox" id="gwMaskEmails" ${masking.maskEmails ? "checked" : ""}><span>脱敏邮箱地址</span></label>
          <label class="gw-adv-check"><input type="checkbox" id="gwMaskPriv" ${masking.maskPrivateKeys ? "checked" : ""}><span>脱敏 PEM / OpenSSH 私钥</span></label>
          <label class="gw-adv-check"><input type="checkbox" id="gwMaskPwd" ${masking.maskPasswords ? "checked" : ""}><span>脱敏 password / secret 字段</span></label>
          <label><span>自定义敏感模式（每行一条正则或文本，至少 3 字符）</span>
            <textarea class="inp" id="gwMaskPatterns" rows="2" placeholder="例如 internal-secret-pattern">${escHtml((masking.customPatterns || []).join("\n"))}</textarea>
          </label>
        </div>
        <div class="gw-adv-actions">
          <button type="button" class="btn p" data-gw-adv="save-masking">保存脱敏设置</button>
        </div>`;
  }

  function restoreMaskingDom(box, masking) {
    const m = normalizeMasking(masking);
    const set = (sel, val) => { const el = box.querySelector(sel); if (el) el.checked = !!val; };
    set("#gwMaskEnabled", m.enabled);
    set("#gwMaskSticky", m.sticky);
    set("#gwMaskKeys", m.maskApiKeys);
    set("#gwMaskEmails", m.maskEmails);
    set("#gwMaskPriv", m.maskPrivateKeys);
    set("#gwMaskPwd", m.maskPasswords);
    const pat = box.querySelector("#gwMaskPatterns");
    if (pat) pat.value = (m.customPatterns || []).join("\n");
  }

  async function loadUsage(box) {
    const ticket = ++state.usageTicket;
    state.usageLoading = true;
    state.usageError = null;
    renderUsagePane(box);
    try {
      const summary = await window.GT_API.gateway.usageSummary({ days: state.usageDays, recentLimit: 40 });
      if (ticket !== state.usageTicket) return;
      state.usageSummary = summary;
    } catch (err) {
      if (ticket !== state.usageTicket) return;
      state.usageError = String(err);
      notify(`读取网关用量账本失败：${state.usageError}`, true);
    } finally {
      if (ticket === state.usageTicket) {
        state.usageLoading = false;
        renderUsagePane(box);
      }
    }
  }

  async function loadClients(box) {
    const ticket = ++state.clientsTicket;
    state.clientsLoading = true;
    state.clientsError = null;
    renderClientResults(box);
    try {
      const [data, drift] = await Promise.all([
        window.GT_API.gateway.injectClients(),
        window.GT_API.gateway.injectDrift().catch(() => []),
      ]);
      if (ticket !== state.clientsTicket) return;
      state.clientsData = data;
      state.drift = drift || [];
    } catch (err) {
      if (ticket !== state.clientsTicket) return;
      state.clientsError = String(err);
      notify(`检测客户端失败：${state.clientsError}`, true);
    } finally {
      if (ticket === state.clientsTicket) {
        state.clientsLoading = false;
        renderClientResults(box);
      }
    }
  }

  function wireDelegation(box) {
    if (!box || box.dataset.gwAdvWired === "1") return;
    box.dataset.gwAdvWired = "1";

    box.addEventListener("change", (e) => {
      if (e.target.id !== "gwInjectTarget") return;
      state.previewTicket++;
      state.preview = null;
      renderClientResults(box);
    });

    box.addEventListener("click", async (e) => {
      const btn = e.target.closest("[data-gw-adv]");
      if (!btn || !state.latestGw) return;
      const act = btn.dataset.gwAdv;
      const gw = state.latestGw;

      try {
        if (act === "usage-days") {
          state.usageDays = Number(btn.dataset.days) || 7;
          await loadUsage(box);
          return;
        }
        if (act === "refresh-usage") {
          await loadUsage(box);
          return;
        }
        if (act === "clear-usage") {
          if (!confirm("确定清空所有本地网关用量账本记录吗？此操作不可撤销。")) return;
          await window.GT_API.gateway.clearUsage();
          state.usageSummary = null;
          await loadUsage(box);
          notify("网关用量账本已清空");
          return;
        }
        if (act === "refresh-clients") {
          await loadClients(box);
          return;
        }
        if (act === "preview-inject") {
          const client = btn.dataset.client;
          const modelId = box.querySelector("#gwInjectTarget").value;
          if (!modelId) throw new Error("请先选择模型");
          const ticket = ++state.previewTicket;
          state.preview = null;
          box.querySelector(".gw-adv-preview-box")?.remove();
          btn.disabled = true;
          btn.textContent = "生成预览…";
          try {
            const items = await window.GT_API.gateway.injectPreview({ client, modelId });
            if (ticket !== state.previewTicket || box.querySelector("#gwInjectTarget").value !== modelId) return;
            state.preview = { client, modelId, items };
            state.reports = [];
            renderClientResults(box);
          } finally {
            btn.disabled = false;
            btn.textContent = "预览接入";
          }
          return;
        }
        if (act === "close-preview") {
          state.preview = null;
          renderClientResults(box);
          return;
        }
        if (act === "apply-inject" || act === "remove-inject") {
          if (!state.preview) throw new Error("请先点击预览接入查看改动详情");
          const { client, modelId } = state.preview;
          // 3C：在跑不拒写，但写入前二次确认（magpie 口径 + 我们的确认门）
          const warn = (state.preview.items || []).map((i) => i.runningWarning).find(Boolean);
          if (act === "apply-inject" && warn && !confirm(warn + "\n仍要写入吗？写入后需重启该工具或开新会话生效。")) return;
          const reports = await lastHelpers.writeGateway(() =>
            act === "apply-inject"
              ? window.GT_API.gateway.injectApply({ client, modelId })
              : window.GT_API.gateway.injectRemove({ client, modelId }),
          );
          state.reports = reports || [];
          state.preview = null;
          notify(act === "apply-inject" ? "客户端网关接入配置已写入" : "已从客户端移除网关接入配置");
          await loadClients(box);
          return;
        }
        if (act === "rollback-inject") {
          const backup = btn.dataset.backup || "";
          if (!backup) return;
          const msg = await window.GT_API.inject.rollback({ backup });
          notify(msg || "已从备份还原");
          await loadClients(box);
          return;
        }
        if (act === "save-masking") {
          const submitted = lastHelpers.ui.submitted(box, btn.closest("[data-gw-masking]"));
          const prevMask = normalizeMasking(gw.masking);
          const nextMask = {
            enabled: !!box.querySelector("#gwMaskEnabled")?.checked,
            sticky: !!box.querySelector("#gwMaskSticky")?.checked,
            maskApiKeys: !!box.querySelector("#gwMaskKeys")?.checked,
            maskEmails: !!box.querySelector("#gwMaskEmails")?.checked,
            maskPrivateKeys: !!box.querySelector("#gwMaskPriv")?.checked,
            maskPasswords: !!box.querySelector("#gwMaskPwd")?.checked,
            customPatterns: (box.querySelector("#gwMaskPatterns")?.value || "")
              .split(/\r?\n/)
              .map((s) => s.trim())
              .filter((s) => s.length >= 3),
          };
          try {
            const next = await lastHelpers.writeGateway(() => window.GT_API.gateway.setMasking({ input: nextMask }));
            lastHelpers.ui.commit(box, submitted);
            lastHelpers.applyStatus(next);
            notify(nextMask.enabled ? "已开启请求脱敏" : "已关闭请求脱敏");
          } catch (err) {
            restoreMaskingDom(box, prevMask);
            notify(`保存脱敏设置失败，已还原原选项：${String(err)}`, true);
          }
          return;
        }
      } catch (err) {
        notify(String(err), true);
      }
    });
  }

  window.GatewayAdvanced = {
    render(box, gw, helpers) {
      if (!box || !gw) return;
      lastHelpers = helpers || lastHelpers;
      state.latestGw = gw;
      wireDelegation(box);
      renderUsagePane(box);
      renderClientResults(box);
      renderMasking(box, gw);
      const active = box.querySelector(".gw-nav-tab.is-active")?.dataset.gwTab;
      if (active) this.onTabShown(active, box, gw, helpers);
    },
    onTabShown(tab, box, gw, helpers) {
      lastHelpers = helpers || lastHelpers;
      state.latestGw = gw || state.latestGw;
      if (tab === "usage" && !state.usageLoading && !state.usageSummary) loadUsage(box);
      if (tab === "connect" && !state.clientsLoading && !state.clientsData) loadClients(box);
    },
  };
})();
