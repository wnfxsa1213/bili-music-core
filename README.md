# bili-music-core

<img src="assets/screenshots/poster.webp" alt="BiliMusic 轻量音乐播放器" width="100%">

一个面向 Windows 的轻量 B 站音乐播放器，为「挂着听歌」这件事而做。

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

当前版本的本机实测数据：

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
## Linux 试用

在 Ubuntu 24.04 x86_64 上可使用 Rust stable 从源码构建。需要桌面会话、中文字体和可用的 ALSA 输出设备。Ubuntu 上可用以下命令准备构建依赖并运行。

```bash
sudo apt install build-essential pkg-config libasound2-dev libssl-dev libfontconfig1-dev fonts-noto-cjk
cargo +stable run --release --locked --bin bili-music-core
```

- 点击标题栏的最小化按钮可在后台播放。关闭窗口会保存进度并退出。
- 音乐库存放在 `$XDG_DATA_HOME/bili-music-core/library.db`，默认使用 `~/.local/share/bili-music-core/library.db`。
- 音频和封面缓存位于 `$XDG_CACHE_HOME/bili-music-core/`，默认使用 `~/.cache/bili-music-core/`。
- Linux 版暂未接入托盘、系统媒体键、全局快捷键、系统主题同步和自动更新。上文性能数据来自 Windows。

## 致谢

感谢参考项目 [licpp/BiliMusic-Desktop](https://github.com/licpp/BiliMusic-Desktop)。它验证了以 B 站作为音乐来源的完整使用场景，也让我看清了后台听歌场景下真正需要的是什么。

感谢 [gh-proxy.org](https://gh-proxy.org/) 提供 GitHub 加速线路，让自动更新在国内网络下也能顺利完成。

同时感谢所有开源依赖的维护者，让这个轻量播放器成为可能。

感谢 [LinuxDo](https://linux.do) 社区提供支持
