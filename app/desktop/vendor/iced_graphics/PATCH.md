# 本地补丁：iced_graphics 0.13.0

## 来源

- 上游：<https://github.com/iced-rs/iced>，crate `iced_graphics` 版本 `0.13.0`，原样取自 crates.io 的发布包（目录里去掉了打包用的 `Cargo.toml.orig`）。
- 许可：MIT，版权归 iced 作者（Héctor Ramón Jiménez）所有，全文见文末。补丁后的文件同样按 MIT 提供。
- 接入方式：`app/desktop/Cargo.toml` 的 `[patch.crates-io]` 把 `iced_graphics` 指到本目录；`Cargo.lock` 里只有这一项从 crates.io 变成本地路径。

## 改了什么

只改 `src/damage.rs`，其余源码与 crates.io 发布包一致。

### 非有限重绘区域排序

`group()` 给局部重绘区域排序时，上游按「区域中心到窗口原点的距离」用
`partial_cmp(..).unwrap_or(Ordering::Equal)` 比较。坐标不是有限数的区域与任何区域比较都得到「相等」，
比较关系不再满足全序，新版标准库的排序检测到后直接 panic。

桌面端 release 配置是 `panic = "abort"`，这个 panic 会让整个程序无提示退出（退出码 `0xC0000409`）。
2026-12-05 实机触发过一次：MiniMax 渠道 Logo 的句柄声明尺寸与像素数据不一致，渲染器拒绝加载，
图片边界与重绘区域算出 NaN（该来源已在 `app/desktop/src/icons.rs` 修掉并有回归）。

补丁仅把比较改为 `f32::total_cmp`，不改距离键：普通区域的排序不变，NaN 也有确定顺序。

### Windows 重新显示窗口

隐藏后系统客户区可能已经丢掉旧画面，但 tiny-skia 仍认为软缓冲有效。图层差异为空时，合成器会在提交前返回。
唤回回调在 Iced 窗口线程标记 `repaint_next_frame()`。`diff` 让这一帧进入提交路径，`group` 消费标记并使用
真实视口；新缓冲直接进 `group` 时也会消费。稳定画面和其它平台继续沿用局部重绘。

## 回归

`app/desktop/src/tests/damage_patch.rs`：

- 有限区域输入下，补丁版的分组结果与照抄的上游原函数逐个相同；
- 夹着 NaN 区域的输入会让上游原函数 panic，补丁版不 panic 且输出全部为有限区域。

`app/desktop/src/tests/window_background.rs` 验证唤回只恢复一次真实视口，空缓存和已有缓存都会结算标记。

## 何时移除

升级后分别复测异常排序及 Windows 隐藏窗口再显示。上游覆盖两条路径后，移除本目录与 `[patch.crates-io]`。

## 许可

```
The MIT License (MIT)

Copyright (c) 2019 Héctor Ramón Jiménez

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```
