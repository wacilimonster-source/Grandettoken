# 原生版 P13/P22 真机验收记录（2026-12-03）

环境：Windows 10.0.26300 x64，用户 `wacil`（管理员组成员，UAC `ConsentPromptBehaviorAdmin=0`，可无提示提权）。
被测：`app/desktop/target/release/tokenscope-desktop.exe`（10.76 MB，release）。

## 验收前发现并修复的两个缺陷

1. **`WebView2Loader.dll` 未随 exe 分发**：加入 wry 后，exe 启动即 `0xC0000135`（缺少 DLL），
   界面完全不出现。已在 `build/build-native.ps1` 构建后从 `webview2-com-sys` 的 x64 产物复制到 exe 同目录。
2. **父进程侧没有抓包超时**：子进程被网页脚本/对话框卡住时，`spawn_capture` 会永久等待 stdout。
   已在 `app/webcapture/src/lib.rs` 加 `timeout_sec + 20s` 的收尸逻辑，超时强制结束子进程并返回错误。

## 网页登录抓包（提权执行）

基线 `msedgewebview2.exe` 总数：26（均属其它应用，无 `webcapture` 命令行）。
验收计数按命令行包含 `...\com.wacil.tokenscope\webcapture\...` 归属，退出后再数。

| 模式 | 结果 | 退出后残留 |
|---|---|---|
| WorkBuddy | 登录窗打开，无已保存会话，20s 超时：`网页登录超时（20 秒）` | capture=0，总数 26 |
| 豆包 | **成功**：`ok=true`，返回 `sessionid/sessionid_ss/sid_guard` 等完整 Cookie；登录态来自本机旧 WebView2 profile | capture=0，总数 26 |
| Qoder（国际） | 登录窗打开，无已保存会话，20s 超时 | capture=0，总数 26 |
| Qoder CN | 登录窗打开；运行中实测 7 个 `msedgewebview2.exe`（PID 30548/33608/36136/31072/53264/2052/54940），无已保存会话，20s 超时 | capture=0，总数 26 |
| GCP 赠金刷新 | **成功**：`ok=true`，payload 返回账号 `014751-1617A9-B05C4C` 与 3 条赠金（$250.53 / $10.00 / 已过期 $300.00） | capture=0，总数 26 |

结论：抓包子进程的启动、WebView2 读取、结果回传、退出收尸链路真机通过；
**WorkBuddy / Qoder / Qoder-CN 需要人工输入账号登录**，本机任何 profile（旧 Tauri、Electron 客户端、Chrome/Edge）
都没有这三站的会话 Cookie，无法由程序代填。三者的失败均为「超时」，不是程序崩溃，退出后残留均为 0。

## P22 性能真机采样（提权启动）

| 形态 | 工作集 | 私有内存 | 20s 空闲 CPU | `msedgewebview2.exe` |
|---|---|---|---|---|
| 托盘隐藏（`--hidden`） | 17.8 MB | 39.6 MB | 0 ms | 26（=基线，无新增） |
| 展开面板 | 20.2–21.2 MB | 25.6 MB | 0 ms | 26（=基线，无新增） |

- 空闲 CPU：20 秒内进程 CPU 增量为 0，满足 0.0%。
- 展开内存 20–21 MB < 75 MB；托盘私有内存 39.6 MB < 50 MB（工作集 17.8 MB）。
- 应用空闲期间没有创建任何 WebView2 进程。
- 24 小时连续压测未执行（本记录只覆盖单次采样）。

## 复现命令

```powershell
# 构建（含 WebView2Loader.dll 复制）
powershell -NoProfile -ExecutionPolicy Bypass -File .\build\build-native.ps1

# 抓包（请求 JSON 由验收脚本临时生成，跑完已清理）
& .\app\desktop\target\release\tokenscope-desktop.exe --capture google-cloud-refresh < req.json

# 过程计数（按 webcapture 命令行归属）
Get-CimInstance Win32_Process | Where-Object { $_.Name -eq 'msedgewebview2.exe' -and $_.CommandLine -match 'webcapture' }
```

## 用户裁决（2026-12-03）

WorkBuddy / Qoder / Qoder-CN 需要人工输入账号；用户选择「先接受当前证据」：
- 豆包与 GCP 刷新为真机成功；
- 三者登录窗均能打开、WebView2 能启动（实测 7 个进程）、超时/关闭后残留为 0，记为**部分通过**；
- 三项的人工登录待后续补验，不阻塞其余 P13 链路（Cookie 读取、结果回传、子进程回收）的结论。

P22 同次裁决：用户接受单次提权采样（托盘 17.8 MB / 私有 39.6 MB、展开 20–21 MB、20s 空闲 CPU 0 ms、WebView2 无新增），
24 小时连续压测作为上线后运维项，不再阻塞 P22 验收。
