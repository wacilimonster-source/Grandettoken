// End-to-end check for the window forms. For every form it asserts:
//   1. body class and the real window size change together (the original bug
//      left the window at panel size while the DOM had already switched)
//   2. every form uses fixed sizing
// On Windows, the final panel must omit WS_THICKFRAME and WS_MAXIMIZEBOX.
//
// Usage: launch-debug.ps1 first, then  node build/verify-form.js [port]
const { execFileSync } = require('child_process');

const PORT = Number(process.argv[2] || process.env.CDP_PORT || 9222);
const WS_THICKFRAME = 0x00040000;
const WS_MAXIMIZEBOX = 0x00010000;

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const near = (a, b, tol = 2) => Math.abs(a - b) <= tol;

// 只接受应用自己的页面。以前是 `find(type==='page') || targets[0]`:当 9222 端口被
// 别人占用(另一个 Chromium、遗留的 Edge WebView)时,脚本会静默连到那个无关页面上,
// 把整套断言跑在它上面 —— 机器读到的结论是错的。找不到就列出候选并失败退出。
const APP_RE = /tauri|grandettoken|tokenscope/i;
function pickAppTarget(targets) {
  const pages = targets.filter((x) => x.type === 'page');
  const t = pages.find((x) => APP_RE.test(`${x.title || ''} ${x.url || ''}`));
  if (!t) {
    console.error(`no app page on port ${PORT} - refusing to attach to an unrelated target`);
    console.error('candidates:');
    for (const x of targets) console.error(`  ${x.type}  ${x.title || '(no title)'}  ${x.url || '(no url)'}`);
  }
  return t || null;
}

async function connect() {
  const targets = await (await fetch(`http://127.0.0.1:${PORT}/json`)).json();
  const t = pickAppTarget(targets);
  if (!t) throw new Error('no app page on port ' + PORT + ' (candidates listed above)');
  const ws = new WebSocket(t.webSocketDebuggerUrl);
  await new Promise((res, rej) => {
    ws.addEventListener('open', res);
    ws.addEventListener('error', () => rej(new Error('websocket error')));
  });

  let id = 0;
  const pending = new Map();
  ws.addEventListener('message', (ev) => {
    const m = JSON.parse(ev.data);
    const cb = pending.get(m.id);
    if (cb) { pending.delete(m.id); cb(m); }
  });

  const evalJs = (expression, awaitPromise = false) =>
    new Promise((res, rej) => {
      const i = ++id;
      pending.set(i, (m) => {
        const ex = m.result && m.result.exceptionDetails;
        if (ex) {
          const desc = (ex.exception && ex.exception.description) || ex.text || 'unknown';
          rej(new Error(String(desc).split('\n')[0]));
        } else {
          res(m.result.result.value);
        }
      });
      ws.send(JSON.stringify({ id: i, method: 'Runtime.evaluate', params: { expression, awaitPromise, returnByValue: true } }));
    });

  // 通用调用:截图 / 模拟透明默认底色这类非 Runtime 域的命令要走这里
  const send = (method, params = {}) =>
    new Promise((res, rej) => {
      const i = ++id;
      pending.set(i, (m) => (m.error ? rej(new Error(`${method}: ${m.error.message}`)) : res(m.result)));
      ws.send(JSON.stringify({ id: i, method, params }));
    });

  return { ws, evalJs, send };
}

// 原生不透明窗口(transparent:false / shadow:false):圆角由 DWM 画在窗口外框上,
// 页面本身必须是直角、无透明边距。若 body 又留 10px 透明边距或自绘圆角,
// 四角会重新出现透明/异色。注意不能开 shadow:true —— 无边框阴影的外扩边距
// 在透明关闭时会被系统刷成白边,一圈白框就是这么来的。
// 抓图后把 PNG 塞回页面里用 canvas 读像素,省掉一个 PNG 解码依赖。
async function cornerAlpha(send, evalJs) {
  // 仍以透明默认底色合成:角上只要不是页面底色,就说明透明边距回来了。
  await send('Emulation.setDefaultBackgroundColorOverride', { color: { r: 0, g: 0, b: 0, a: 0 } });
  await sleep(400);
  const shot = await send('Page.captureScreenshot', { format: 'png' });
  const raw = await evalJs(`(async () => {
    const img = new Image();
    img.src = 'data:image/png;base64,${shot.data}';
    await img.decode();
    const c = document.createElement('canvas');
    c.width = img.width; c.height = img.height;
    const g = c.getContext('2d');
    g.drawImage(img, 0, 0);
    const at = (x, y) => [...g.getImageData(x, y, 1, 1).data];
    return JSON.stringify({
      w: img.width, h: img.height,
      tl: at(1, 1), tr: at(img.width - 2, 1),
      bl: at(1, img.height - 2), br: at(img.width - 2, img.height - 2),
      ct: at(img.width >> 1, img.height >> 1),
    });
  })()`, true);
  await send('Emulation.setDefaultBackgroundColorOverride', {});
  const p = JSON.parse(raw);
  const corners = [p.tl, p.tr, p.bl, p.br];
  return { ...p, corners, cornerAlpha: Math.max(...corners.map((c) => c[3])), centerAlpha: p.ct[3] };
}

(async () => {
  const { ws, evalJs, send } = await connect();
  const rows = [];
  let ok = true;
  const previous = JSON.parse(await evalJs(`JSON.stringify({ compact: CFG.compactEnabled, form: currentForm() })`));
  try {
    await evalJs('CFG.compactEnabled = true');
    for (const form of ['compact', 'pill', 'panel']) {
        // Compact reflow may queue another form switch after this promise settles.
        await evalJs(`applyForm(${JSON.stringify(form)}, false)`, true);
        await sleep(900);

        const state = JSON.parse(await evalJs(`(async () => {
          const rows = [...document.querySelectorAll('#list .row')];
          const visible = rows.filter((r) => r.style.display !== 'none').length;
          const badge = document.querySelector('#list .more');
          const form = ${JSON.stringify(form)};
          const outer = await appWindow.outerSize();
          const inner = await appWindow.innerSize();
          return JSON.stringify({
            bodyClass: document.body.className,
            w: window.innerWidth,
            h: window.innerHeight,
            want: formSize(form, form === 'panel' ? await monitorInfo() : null),
            tbar: getComputedStyle(document.querySelector('.tbar')).display,
            resizable: await appWindow.isResizable(),
            radius: getComputedStyle(document.body).borderRadius,
            margin: getComputedStyle(document.body).margin,
            frame: { w: outer.width - inner.width, h: outer.height - inner.height },
            rows: rows.length,
            visible,
            badge: badge ? badge.textContent : null
          });
        })()`, true));

        const [ew, eh] = state.want;
        const sizeOk = near(state.w, ew) && near(state.h, eh);
        const classOk = state.bodyClass.includes('form-' + form);
        // 无边框窗口不应有外扩的阴影/缩放边距:那圈边距在透明关闭时会被系统
        // 刷成白边。outer 与 inner 必须一致(允许 DPI 取整差 1px)。
        const frameOk = Math.abs(state.frame.w) <= 1 && Math.abs(state.frame.h) <= 1;
        // 行可见性:面板必须显示全部行(紧凑条藏起来的行要还原);
        // 紧凑条若有隐藏行,数目必须和 "+N" 徽标对得上
        let rowsOk = true;
        if (state.rows > 0) {
          const hidden = state.rows - state.visible;
          if (form === 'panel') rowsOk = hidden === 0;
          else rowsOk = hidden === 0 ? state.badge === null : state.badge === '+' + hidden;
        }
        // 胶囊形态额外验:原生不透明窗口的页面四角不透明且没有自绘边距
        let corner = null;
        let cornerOk = true;
        if (form === 'pill') {
          corner = await cornerAlpha(send, evalJs);
          // 胶囊形态本身可以保留 999px 圆角(页面底色仍铺满窗口);
          // 真正要守住的是"四角不透明 + 没有 10px 透明边距"。
          cornerOk = corner.cornerAlpha === 255 && corner.centerAlpha > 200
            && state.margin === '0px';
        }
        const resizableOk = state.resizable === false;
        const pass = sizeOk && classOk && resizableOk && rowsOk && cornerOk && frameOk;
        if (!pass) ok = false;
        rows.push({ form, ...state, ew, eh, sizeOk, classOk, rowsOk, corner, cornerOk, frameOk, pass });
    }

    // Read the same window as CDP, even when an installed copy is also running.
    let style = null;
    let styleErr = null;
    try {
      const helper = require('path').join(__dirname, 'win-style.ps1');
      const args = ['-NoProfile', '-File', helper];
      if (process.env.CDP_APP_PID) args.push('-AppProcessId', process.env.CDP_APP_PID);
      const out = execFileSync('powershell', args, { encoding: 'utf8', timeout: 20000 }).trim();
      if (!/^[0-9A-F]{8}$/i.test(out)) styleErr = `unexpected output: ${out}`;
      else style = parseInt(out, 16);
    } catch (e) {
      styleErr = [e.message, e.stderr, e.stdout].filter(Boolean).join(' | ').replace(/\s+/g, ' ').slice(0, 300);
    }

    console.log('=== form verification ===');
    for (const r of rows) {
      console.log(
        `  ${r.form.padEnd(8)} body=${r.bodyClass.padEnd(18)} tbar=${r.tbar.padEnd(6)} window=${r.w}x${r.h} expected=${r.ew}x${r.eh}  ` +
        `switch=${r.sizeOk && r.classOk ? 'PASS' : 'FAIL'}  resizable=${r.resizable ? 'yes' : 'no'}  ` +
        `frame=${r.frame.w}x${r.frame.h} ${r.frameOk ? 'PASS' : 'FAIL(白边/外扩边距)'}  ` +
        `rows=${r.visible}/${r.rows}${r.badge ? ' (' + r.badge + ')' : ''} ${r.rowsOk ? 'PASS' : 'FAIL(rows)'}`
      );
      if (r.corner) {
        console.log(
          `           corners alpha=${r.corner.cornerAlpha} center alpha=${r.corner.centerAlpha} ` +
          `radius=${r.radius} margin=${r.margin} (${r.corner.w}x${r.corner.h})  ` +
          `${r.cornerOk ? 'PASS 四角不透明且无边距' : 'FAIL 角上透明或仍有自绘边距'}`
        );
      }
    }

    if (styleErr) {
      ok = false;
      console.log(`  win32 style          = UNKNOWN (${styleErr})`);
    } else {
      const thick = (style & WS_THICKFRAME) !== 0;
      const maxbox = (style & WS_MAXIMIZEBOX) !== 0;
      const styleOk = !thick && !maxbox;
      if (!styleOk) ok = false;
      console.log(
        `  win32 style          0x${style.toString(16).padStart(8, '0')}  ` +
        `WS_THICKFRAME(resize border)=${thick ? 'YES(BAD)' : 'no'}  ` +
        `WS_MAXIMIZEBOX=${maxbox ? 'YES(BAD)' : 'no'}  panel-fixed=${styleOk ? 'PASS' : 'FAIL'}`
      );
    }

  } finally {
    try {
      await evalJs(`CFG.compactEnabled = ${Boolean(previous.compact)}; applyForm(${JSON.stringify(previous.form)}, false)`, true);
    } finally {
      ws.close();
    }
  }
  process.exit(ok ? 0 : 1);
})().catch((e) => {
  console.error('verify failed:', e.message || e);
  process.exit(1);
});
