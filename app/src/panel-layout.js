/* 面板布局、渠道收起组与缩略摘要。 */
(() => {
  const layouts = ["single", "double", "thumbnail"];
  const foldStorageKey = "panel-folded-channels";
  let foldedChannels = new Set();
  let foldGroupOpen = false;
  let saving = false;
  let frame = 0;
  let calendarKey = null;

  try {
    const saved = JSON.parse(localStorage.getItem(foldStorageKey));
    if (Array.isArray(saved)) foldedChannels = new Set(saved.filter(id => typeof id === "string"));
  } catch { /* silent: 没有可用的收起偏好时显示全部渠道 */ }

  const isFoldedChannel = id => foldedChannels.has(id);
  const usesFoldGroup = () => panelLayout() === "single" && foldedChannels.size > 0;

  function pickFoldedChannel(id) {
    const next = new Set(foldedChannels);
    if (!next.delete(id)) next.add(id);
    try {
      localStorage.setItem(foldStorageKey, JSON.stringify([...next]));
    } catch (error) {
      showToast("保存收起渠道失败。" + error, true);
      return;
    }
    foldedChannels = next;
    foldGroupOpen = false;
    render();
  }

  function setFoldGroupOpen(open = !foldGroupOpen) {
    if (foldGroupOpen === open) return;
    foldGroupOpen = open;
    render();
  }

  function channelItems(channels) {
    const card = c => ({ key: "row:" + c.id, html: renderRow(c) });
    if (currentForm() !== "panel" || !usesFoldGroup()) return channels.map(card);
    const folded = channels.filter(c => isFoldedChannel(c.id));
    if (!folded.length) return channels.map(card);
    const items = channels.filter(c => !isFoldedChannel(c.id)).map(card);
    const label = `${foldGroupOpen ? "收起" : "展开"} ${folded.length} 个渠道`;
    items.push({ key: "channel-fold-group", html: `<button type="button" class="btn channel-fold-group" data-act="channel-fold-group" aria-expanded="${foldGroupOpen}">
      ${label}<svg aria-hidden="true"><use href="#i-chev"/></svg></button>` });
    if (foldGroupOpen) items.push(...folded.map(card));
    return items;
  }

  function normalize(layout) {
    return layouts.includes(layout) ? layout : "single";
  }

  function update(layout) {
    layout = normalize(layout);
    for (const name of layouts) document.body.classList.toggle(`layout-${name}`, layout === name);
    document.querySelectorAll("#lkLayout [data-layout], #cfgLayout [data-layout]").forEach(button => {
      button.setAttribute("aria-pressed", String(button.dataset.layout === layout));
      button.disabled = saving;
    });
    schedule();
  }

  async function select(layout) {
    const next = normalize(layout);
    const previous = panelLayout();
    if (saving || next === previous) return;
    saving = true;
    CFG.panelLayout = next;
    update(next);
    try {
      if (!await saveCfg("窗口布局")) CFG.panelLayout = previous;
      if (currentForm() === "panel") await applyForm("panel", false, true);
    } catch (error) {
      showToast("切换窗口失败:" + error, true);
    } finally {
      saving = false;
      update(panelLayout());
      render({});
    }
  }

  function windowValue(w) {
    return w && Number.isFinite(w.remainPercent) ? `${dispPct(w.remainPercent).toFixed(0)}%` : "未知";
  }

  function expiryDate(at, now = Date.now()) {
    const date = new Date(at * 1000);
    const today = new Date(now);
    if (!Number.isFinite(at) || at <= 0 || !Number.isFinite(date.getTime())) return "日期未知";
    // 用本地日历字段构造日序，避免夏令时的 23/25 小时日改变周归属。
    const day = value => Date.UTC(value.getFullYear(), value.getMonth(), value.getDate()) / 86400000;
    const monday = value => day(value) - (value.getDay() + 6) % 7;
    const currentWeek = monday(today);
    const targetWeek = monday(date);
    const distance = day(date) - day(today);
    const label = ["今天", "明天", "后天"][distance] ??
      (targetWeek === currentWeek ? "本周" : targetWeek === currentWeek + 7 ? "下周" : "周") + "日一二三四五六"[date.getDay()];
    const year = date.getFullYear() === today.getFullYear() ? "" : date.getFullYear() + "-";
    return `${year}${fmtDay(at)} ${label}`;
  }

  function dateTitle(date) {
    const at = date.getTime() / 1000;
    return `${date.getFullYear()}-${fmtDay(at)} 周${"日一二三四五六"[date.getDay()]} ${fmtClock(at)}`;
  }

  function expiryDateHtml(at) {
    const date = new Date(at * 1000);
    if (!Number.isFinite(at) || at <= 0 || !Number.isFinite(date.getTime())) return "日期未知";
    const full = dateTitle(date);
    return `<span data-points-expiry="${at}" title="${esc(full)}">${esc(expiryDate(at))}</span>`;
  }

  function weeklyResetText(at, prefix = false, month = false) {
    const head = month ? "月重置" : "周重置";
    if (!Number.isFinite(at) || at <= 0) return head + "未知";
    if (at <= Date.now()) return head + "待刷新";
    return prefix ? head + " " + expiryDate(at / 1000) : expiryDate(at / 1000) + "重置";
  }

  function weeklyReset(c, prefix = false) {
    const windows = c.windows || [];
    const free = window.CodexPlan && window.CodexPlan.isFree(c);
    const weekly = isAntigravity(c) ? windows.find(w => w.key === "gemini-weekly") :
      windows.find(w => w.key === "weekly") || windows.find(w => w.label === "本周")
      || (free ? windows.find(w => w.main) || windows[0] : null);
    const at = resetMs(weekly);
    const month = weekly ? weekly.key === "monthly" : free;
    const title = (isAntigravity(c) ? "Gemini 周额度下次重置" : (month ? "月" : "周") + "额度下次重置") +
      (at === null ? "时间未知" : " · " + dateTitle(new Date(at)));
    return `<span class="thumb-week-reset" data-weekly-reset="${at ?? ""}" data-weekly-prefix="${prefix}" data-weekly-month="${month ? "1" : "0"}" title="${esc(title)}">${esc(weeklyResetText(at, prefix, month))}</span>`;
  }

  function gemini(c) {
    const windows = (c.windows || []).filter(w => w.key === "gemini-weekly" || w.key === "gemini-5h");
    const main = windows.find(w => w.key === "gemini-weekly") || windows[0];
    const limited = windows.some(w => w.status === "rate-limited" || w.remainPercent === 0);
    const channel = { ...c, windows, remaining: main && Number.isFinite(main.remainPercent) ? main.remainPercent : null, limited };
    const health = hvRow(c.id);
    if (!c.hasKey || !c.valid || c.stale || health && ["auth", "error", "stale"].includes(health.state)) {
      return { channel, health: { ...health, secondary: null, bindingWindow: null,
        qualifier: health && health.state === "limited" ? null : health && health.qualifier }, tone: "off", dot: c.hasKey ? "st" : "off" };
    }
    const tones = windows.map(w => quotaTone(channel, w));
    const tone = limited || tones.includes("bad") ? "bad" : tones.includes("warn") ? "warn" : tones.includes("ok") ? "ok" : "off";
    return { channel, tone, dot: { bad: "b", warn: "w", off: "off", ok: "" }[tone],
      health: { ...health, state: limited ? "limited" : "fresh", tone, tier: limited ? 0 : 1,
        secondary: null, qualifier: null, bindingWindow: null } };
  }

  function countdown(at, suffix) {
    return fmtResetTightShort(at) + (at > Date.now() ? suffix : "");
  }

  function windowTime(w, suffix = "后重置") {
    const at = resetMs(w);
    if (at === null) return "重置未知";
    return `<span data-thumbnail-reset="${at}" data-thumbnail-suffix="${suffix}">${esc(countdown(at, suffix))}</span>`;
  }

  function summary(c, row) {
    const { noKey, failed, isOld, mw, sub, subVal, railLeft, railRight, winWarn, claimWarn } = row;
    let label = c.id === "google-cloud" ? "赠金余额" : c.kind === "percent" ? (CFG.showUsed ? "已用额度" : "剩余额度") : "余额";
    let status = railLeft || sub || subVal;
    let end = railRight || "";
    let detail = [sub, subVal, railLeft, railRight, winWarn, claimWarn].map(plainText).filter(Boolean).join(" · ");
    const health = hvRow(c.id);
    const auth = health && health.state === "auth" || c.recovery && c.recovery.phase === "auth";
    if (mw) {
      label = mw.label;
      if (isAntigravity(c)) label = mw.key === "gemini-weekly" ? "Gemini周" : mw.key === "gemini-5h" ? "Gemini5h" : mw.label;
      label += CFG.showUsed ? "已用" : "剩余";
    }
    const archivedAccount = isAntigravity(c) && c.id !== "antigravity" && c.valid && c.stale;
    if (noKey || failed || isOld && !archivedAccount || auth) {
      const state = noKey ? "待登录/配置" : auth ? "登录失效" : failed && c.remaining == null ? "读取失败" : "数据已旧";
      status = esc(state) + (sub ? " · " + sub : "");
      end = "";
    } else if (c.id === "codex" && mw) {
      const short = (c.windows || []).find(w => w.label === "5 小时");
      const cards = c.resetCredits && c.resetCredits.availableCount;
      const free = window.CodexPlan && window.CodexPlan.isFree(c);
      status = free ? `免费版 · ${esc(mw.label)}窗` : `重置卡 ${cards == null ? "未知" : esc(cards) + " 张"}`;
      end = free ? windowTime(mw) : `5h${CFG.showUsed ? "已用" : "剩"} ${windowValue(short)}`;
      if (!free && short && (short.status === "rate-limited" || short.remainPercent === 0)) {
        status = `5h 已耗尽 · 卡 ${cards == null ? "未知" : esc(cards)}`;
        end = windowTime(short, "后恢复");
      }
    } else if (isAntigravity(c)) {
      const wins = c.windows || [];
      const short = wins.find(w => w.key === "gemini-5h");
      const limitedWins = wins.filter(w => w.status === "rate-limited" || w.remainPercent === 0);
      const limited = limitedWins.find(w => health && (w.key === health.bindingWindow || w.label === health.bindingWindow)) || limitedWins[0];
      status = `G5h${CFG.showUsed ? "用" : "剩"} ${windowValue(short)}`;
      end = short ? windowTime(short) : "";
      if (limited) end = `限流 ${windowTime(limited, "后恢复")}`;
      if (archivedAccount) end = wins.some(w => resetMs(w) !== null && resetMs(w) <= Date.now()) ? "重置待刷新" : "";
      detail = [detail, limited ? `${limited.label}限流` : ""].filter(Boolean).join(" · ");
    } else if (c.limited) {
      status = `限流 · ${railLeft || sub}`;
      end = "";
    } else if (winWarn || claimWarn) {
      status = esc(plainText(winWarn || claimWarn));
      end = "";
    } else if (c.id === "google-cloud" && window.GoogleCloudUI) {
      const rail = window.GoogleCloudUI.rail(c, true);
      status = rail.left;
      end = rail.right;
    } else if (c.kind === "points") {
      const next = window.ExpiryUI.nextEvent(c);
      if (next) {
        status = next.type === "account" ? "账户额度到期" :
          `${esc(points(next.entry.amount))} ${esc(c.unit && c.unit !== "credits" ? c.unit : "分")}将到期`;
        end = expiryDateHtml(next.at);
      }
      else status = railLeft || railRight || sub;
    } else if (mw) {
      status = "重置";
      end = windowTime(mw);
    }
    if (isAntigravity(c) && c.id !== "antigravity" && window.AntigravityUI) {
      end = window.AntigravityUI.accountStatus(c, true);
    }
    const text = plainText(status) + (end ? " · " + plainText(end) : "");
    const full = [...new Set([text, detail].filter(Boolean))].join(" · ");
    const shortName = c.id === "google-cloud" ? "Gemini · GCP" : c.name;
    const weekly = (c.id === "codex" || isAntigravity(c)) && !noKey && !failed && (!isOld || archivedAccount) && !auth ? weeklyReset(c) : "";
    return {
      label: `<span class="thumb-window${weekly ? " has-week-reset" : ""}" title="${esc(label)}"><span class="thumb-caption">${esc(label)}</span>${weekly}</span>`,
      name: `<span class="thumb-name" title="${esc(c.name)}">${esc(shortName)}</span>`,
      html: `<div class="thumb-status" role="note" title="${esc(full)}" aria-label="${esc(full)}"><span class="thumb-status-main">${status || "&nbsp;"}</span><span class="thumb-status-end">${end}</span></div>`,
    };
  }

  function fit() {
    frame = 0;
    const list = document.getElementById("list");
    if (!list || !document.body.classList.contains("layout-thumbnail") || currentForm() !== "panel") return;
    const rows = [...list.querySelectorAll(":scope > .row")];
    const label = document.getElementById("thumbnailCount");
    const total = CHANNELS.filter(c => c.hasKey && !c.hidden).length;
    setTextIfChanged(document.getElementById("thumbnailMetric"), CFG.showUsed ? "余额 / 已用额度" : "余额 / 剩余额度");
    const filtered = rows.length !== total;
    setTextIfChanged(label, filtered ? `显示 ${rows.length} / ${total} 个渠道` : `全部 ${total} 个渠道`);
    const style = getComputedStyle(list);
    const gap = parseFloat(style.rowGap) || 0;
    const lines = Math.ceil(rows.length / 2);
    const extras = [...list.children].filter(el => !el.classList.contains("row"));
    const extraHeight = extras.reduce((sum, el) => sum + el.getBoundingClientRect().height + gap, 0);
    const room = list.clientHeight - parseFloat(style.paddingTop) - parseFloat(style.paddingBottom) - extraHeight;
    const u = fsU();
    const height = lines ? Math.max(68 * u, Math.min(80 * u, (room - gap * (lines - 1)) / lines)) : 80 * u;
    list.style.setProperty("--thumb-card-h", `${Math.floor(height)}px`);
    const values = rows.map(row => row.querySelector(".val .v"));
    values.forEach(value => {
      value.style.setProperty("--thumb-value-font", `${22 * u}px`);
      value.title = plainText(value.innerHTML);
    });
    const sizes = values.map(value => ({ width: value.clientWidth, scroll: value.scrollWidth }));
    values.forEach((value, i) => {
      const { width, scroll } = sizes[i];
      if (scroll > width && width > 0) value.style.setProperty("--thumb-value-font", `${Math.max(14 * u, 22 * u * width / scroll)}px`);
    });
  }

  function schedule() {
    if (!frame) frame = requestAnimationFrame(fit);
  }

  function tick() {
    document.querySelectorAll("[data-thumbnail-reset]").forEach(el => {
      setTextIfChanged(el, countdown(Number(el.dataset.thumbnailReset), el.dataset.thumbnailSuffix || ""));
    });
    document.querySelectorAll("[data-weekly-reset]").forEach(el => {
      setTextIfChanged(el, weeklyResetText(el.dataset.weeklyReset ? Number(el.dataset.weeklyReset) : null, el.dataset.weeklyPrefix === "true", el.dataset.weeklyMonth === "1"));
    });
    const now = new Date();
    const key = [now.getFullYear(), now.getMonth(), now.getDate(), now.getTimezoneOffset()].join("/");
    const changed = calendarKey !== null && calendarKey !== key;
    calendarKey = key;
    if (changed && document.querySelector('[data-points-expiry], [data-weekly-reset], [data-id="google-cloud"]')) render({});
  }

  document.getElementById("lkLayout").addEventListener("click", event => {
    const button = event.target.closest("[data-layout]");
    if (button) setPanelLayout(button.dataset.layout);
  });
  window.addEventListener("resize", schedule);
  if (typeof ResizeObserver === "function") new ResizeObserver(schedule).observe(document.getElementById("list"));
  window.PanelLayoutUI = { normalize, update, select, summary, schedule, tick, gemini, expiryDate, expiryDateHtml,
    weeklyReset, channelItems, isFoldedChannel, usesFoldGroup, pickFoldedChannel, setFoldGroupOpen };
})();
