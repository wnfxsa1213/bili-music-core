# 第三方组件声明

BiliMusic（即 bili-music-core）使用 Rust 生态的开源组件构建。本文件列出直接依赖及其许可证，并说明与本项目 GPL-3.0 授权的兼容关系。完整依赖树（含间接依赖，共约 670 个包）可用 `cargo metadata --format-version 1` 复现，也可从 [Cargo.lock](Cargo.lock) 逐项对应到具体版本。

## 直接依赖

| 组件 | 版本 | 许可证 | 用途 |
| --- | --- | --- | --- |
| [slint](https://github.com/slint-ui/slint) | 1.19.1 | GPL-3.0-only / Slint Royalty-free 2.0 / Slint Software 3.0 | 界面框架 |
| [cpal](https://github.com/RustAudio/cpal) | 0.18.2 | Apache-2.0 | 音频输出 |
| [symphonia](https://github.com/pdeljanov/Symphonia) | 0.6.1 | MPL-2.0 | AAC / MP4 解码 |
| [rusqlite](https://github.com/rusqlite/rusqlite) | 0.44.0 | MIT | SQLite 绑定（音乐库存储） |
| [reqwest](https://github.com/seanmonstar/reqwest) | 0.13.5 | MIT OR Apache-2.0 | HTTP 客户端 |
| [tokio](https://github.com/tokio-rs/tokio) | 1.55.1 | MIT | 异步运行时 |
| [ksni](https://crates.io/crates/ksni) | 0.3.9 | Unlicense | Linux 系统托盘 |
| [zbus](https://crates.io/crates/zbus) | 5.19.1 | MIT | Linux D-Bus 与 MPRIS |
| [ashpd](https://crates.io/crates/ashpd) | 0.13.13 | MIT | XDG Portal 配色及快捷键 |
| [x11rb](https://crates.io/crates/x11rb) | 0.13.2 | MIT OR Apache-2.0 | X11 快捷键 |
| [url](https://crates.io/crates/url) | 2.5.9 | MIT OR Apache-2.0 | 本地封面地址 |
| [futures-lite](https://crates.io/crates/futures-lite) | 2.7.0 | Apache-2.0 OR MIT | 异步事件流 |
| [tempfile](https://crates.io/crates/tempfile) | 3.27.0 | MIT OR Apache-2.0 | Linux 临时文件和原子安装 |
| [tray-icon](https://github.com/tauri-apps/tray-icon) | 0.29.0 | MIT OR Apache-2.0 | 系统托盘图标 |
| [hound](https://github.com/ruuda/hound) | 3.5.1 | Apache-2.0 | WAV 写入 |
| [serde](https://github.com/serde-rs/serde) | 1.0.230 | MIT OR Apache-2.0 | 序列化 |
| [serde_json](https://github.com/serde-rs/json) | 1.0.157 | MIT OR Apache-2.0 | JSON 解析 |
| [image](https://github.com/image-rs/image) | 0.25.10 | MIT OR Apache-2.0 | 图片解码 |
| [sha2](https://github.com/RustCrypto/hashes) | 0.10.9 | MIT OR Apache-2.0 | 哈希（更新包校验） |
| [ed25519-dalek](https://github.com/dalek-cryptography/ed25519-dalek) | 2.2.0 | BSD-3-Clause | 更新包签名校验 |

## 许可证兼容性

本项目以 GPL-3.0 发布。上表所有组件与本项目授权兼容，逐项说明如下。

**slint —— 为什么本项目必须是 GPL-3.0。** slint 提供三选一的授权：GPL-3.0、Slint Royalty-free 2.0（需在界面显示其署名）或 Slint Software 3.0（商业授权）。本项目选择 GPL-3.0 分支，因此可以不分发额外署名、不购买商业授权，同时把完整的源码开放出来。换成 MIT 之类的宽松授权并不合法——这也是本仓库采用 GPL-3.0 的直接原因。

**symphonia —— MPL-2.0 与 GPL-3.0 兼容。** MPL-2.0 是文件级 copyleft，条款与 GPL-3.0 明确互相兼容。含义是：如果有人修改了 symphonia 自身的源文件再分发，那些被修改的文件必须继续以 MPL-2.0 公开；但本项目自己的代码不受此约束。本项目以未修改的官方 crate 引用 symphonia，未改动其源文件。

**其余组件**均为 MIT / Apache-2.0 / BSD / Zlib / ISC / Unicode-3.0 / BSL-1.0 / Unlicense / CC0 这类宽松许可证，与本项目授权兼容，唯一要求是保留版权与许可声明——本文件即为该声明。

## 间接依赖概况

完整依赖树按许可证归类如下（截至本文更新时）：

| 许可证 | 包数量 |
| --- | --- |
| MIT OR Apache-2.0 及等价的双许可写法 | 约 360 |
| MIT | 约 170 |
| Apache-2.0（含带 LLVM-exception 的写法） | 约 40 |
| Unicode-3.0（ICU4X 相关） | 27 |
| Zlib 及多选许可 | 约 30 |
| BSD 系列（2/3-Clause 及其组合） | 约 15 |
| MPL-2.0（symphonia 系列与 option-ext） | 7 |
| GPL-3.0-only（slint 系列） | 13 |
| BSL-1.0、ISC、Unlicense、CC0、LGPL-2.1-or-later 作为可选项 | 少量 |

**没有 AGPL、SSPL 或其他禁止商业使用的许可证**，也没有不带许可证声明的包。

需要特别说明两项：

- `r-efi` 的许可证为 `MIT OR Apache-2.0 OR LGPL-2.1-or-later`，是三选一，本项目按宽松分支理解，不引入 LGPL 义务。
- `option-ext` 为 MPL-2.0，与 GPL-3.0 兼容，理由同 symphonia。

## 平台相关的间接依赖

依赖树中包含大量 Linux（Wayland / X11 / GTK）与 macOS 平台的条件依赖，它们来自 slint 与 cpal 的跨平台支持，**在 Windows 构建中不参与编译、不进入最终二进制**。Linux 版会编译其中适用于当前目标的依赖，桌面托盘使用 ksni。

## 字体与图标

本软件使用的图标为项目自有资源。界面渲染使用系统字体，不随软件分发字体文件。

## 音频与封面内容

本软件播放的音频、显示的封面均来自 B 站，版权归原作者与平台所有。这些内容不属于本软件的代码或依赖，不适用本文件。

## 如何获取完整清单

在本仓库根目录执行：

```powershell
cargo metadata --format-version 1 --locked | ConvertFrom-Json |
  ForEach-Object { $_.packages } |
  Select-Object name, version, license, repository |
  Sort-Object name
```

需要某组件的完整许可证原文时，可在 `~/.cargo/registry/src/` 下对应的包目录中找到其 `LICENSE` 文件，或访问上表链接的项目主页。

## 联系

对声明有疑问，可以在 [GitHub 仓库](https://github.com/bd-dxg/bili-music-core/issues) 提 issue。
