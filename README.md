# bili-music-core · Linux 独立版

[wnfxsa1213/bili-music-core](https://github.com/wnfxsa1213/bili-music-core) 独立维护 Linux 桌面适配，基于 [bd-dxg/bili-music-core](https://github.com/bd-dxg/bili-music-core) 开发。上游继续维护 Windows。Linux 的问题、补丁和版本发布请使用本仓库。许可证沿用 GPL-3.0-only。

## 在 Linux 上运行

已在 Ubuntu 24.04 x86_64 上测试。需要桌面会话、中文字体和可用的 ALSA 输出设备。首次构建需要 Rust stable 和以下依赖。

```bash
sudo apt install build-essential pkg-config libasound2-dev libssl-dev libfontconfig1-dev fonts-noto-cjk
cargo +stable build --release --locked --bin bili-music-core
./target/release/bili-music-core
```

如需便携版静默更新，把程序安装到主目录下由自己独占写入的目录。以下命令会将本次构建安装到独立目录。

```bash
install -d -m 755 "$HOME/.local/opt/bili-music-core"
install -m 755 target/release/bili-music-core "$HOME/.local/opt/bili-music-core/bili-music-core"
"$HOME/.local/opt/bili-music-core/bili-music-core"
```

## 桌面功能

| 功能 | 使用方式 |
| --- | --- |
| 系统托盘 | 使用 StatusNotifierItem。面板支持时默认关闭到托盘，点击图标可恢复，菜单可切歌、暂停或退出。在设置中可改为直接退出。无托盘时关闭即退出，面板消失时自动恢复隐藏的窗口。GNOME 可启用 AppIndicator 扩展。 |
| 媒体键 | 通过 MPRIS 2 连接系统媒体面板，支持播放、暂停、上下一首、停止、音量、定位和曲目信息。X11 还会尝试注册桌面未占用的 XF86 媒体键。 |
| 全局快捷键 | 默认 Ctrl+Alt+P 播放或暂停，Ctrl+Alt+← / → 切歌，Ctrl+Alt+H 切换窗口。可在设置中改为字母、数字或方向键。 |
| 主题同步 | 使用 XDG Settings 的 color-scheme。深色偏好使用深色，浅色或无偏好使用浅色。无此接口时保留启动配色。 |
| 自动更新 | 设置中可选不自动检查、仅提示、静默更新。仅检查本 fork 的 Linux x86_64 正式发布，静默模式在真正退出时安装，下一次启动生效。 |

X11 快捷键通过 X Server 注册，冲突时在设置中显示失败的动作。Wayland 需要支持 GlobalShortcuts 的桌面 Portal 和用户授权，最终组合键以桌面批准的值为准。桌面缺少相应服务时，仍可使用窗口内的播放控件和最小化按钮。

音乐库位于 `$XDG_DATA_HOME/bili-music-core/library.db`，默认使用 `~/.local/share/bili-music-core/library.db`。音频、封面和更新缓存位于 `$XDG_CACHE_HOME/bili-music-core/`，默认使用 `~/.cache/bili-music-core/`。

[Linux 维护与签名发布](docs/linux.md) 介绍了发布包、版本校验和桌面测试。以下截图和性能数字来自 Windows 上游版本。

<img src="assets/screenshots/poster.webp" alt="BiliMusic 轻量音乐播放器" width="100%">

这是一个用 Rust 和 Slint 开发的轻量 B 站音乐播放器。

它不需要浏览器内核，也没有复杂的页面渲染负担：打开后可以搜索 B 站音乐、整理自己的音乐库和歌单，然后关闭主窗口，让它安静地待在系统托盘里继续播放。

![主界面](assets/screenshots/main-window.webp)

## 它能做什么

- 搜索 B 站音乐（搜索结果会显示播放量），或通过 BV 号、视频链接（含 b23.tv 短链）添加歌曲
- 管理音乐库、「我喜欢的」与自定义歌单，在音乐库、最近播放等视图中都能把歌曲加到歌单
- 播放队列管理
- 关闭窗口后最小化到系统托盘，继续播放
- 支持系统媒体键和全局快捷键控制播放
- 记住播放位置、音量、播放模式和上次播放的歌曲
- 跟随系统浅色/深色主题自动切换
- 自动检查更新，新版本在后台静默下载，退出时替换、下次启动生效
- 可选本地音频缓存（默认关闭，首次启动时询问）：启用后自动缓存歌单里的歌曲，已缓存的歌可以离线播放

![设置界面](assets/screenshots/settings-dialog.webp)

## 性能与资源占用

性能优先是这个项目最重要的取舍。目标不是塞进尽可能多的功能，而是在长期挂机听歌时尽量少占内存、少占 CPU、少打扰系统。

上游 Windows 版本的本机实测数据：

| 场景 | 任务管理器默认「内存」列 | 私有提交（提交大小） |
| --- | --- | --- |
| 启动后空闲 | 约 8～9 MB | 约 10 MB |
| 播放 B 站音乐 | 约 11～12 MB | 约 14 MB |


## 理念

挂机听歌，性能优先，尽可能不占内存。

音乐播放器可以在后台待上一整天，不应该因为一个界面框架就额外吃掉几百 MB 内存。所以这里优先做减法：保留真正需要的音乐管理和播放能力，把资源留给游戏、开发工具和其他正在运行的程序。

## 声明

- [隐私声明](PRIVACY.md)：本软件会访问什么、在本地保存什么、不会做什么
- [第三方组件声明](THIRD-PARTY.md)：依赖清单与许可证兼容性说明
- [授权协议](LICENSE)：GPL-3.0

## 致谢

感谢参考项目 [licpp/BiliMusic-Desktop](https://github.com/licpp/BiliMusic-Desktop)。它验证了以 B 站作为音乐来源的完整使用场景，也让我看清了后台听歌场景下真正需要的是什么。

感谢 [gh-proxy.org](https://gh-proxy.org/) 提供 GitHub 加速线路，让自动更新在国内网络下也能顺利完成。

同时感谢所有开源依赖的维护者，让这个轻量播放器成为可能。

感谢 [LinuxDo](https://linux.do) 社区提供支持
