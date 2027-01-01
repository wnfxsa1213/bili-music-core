# Linux 维护与发布

本 fork 的 main 和 linux 分支包含 Linux 改动。合并上游时保留 Linux 发布地址、签名域与公钥。Windows 构建继续使用其原有的更新通道。

## 在本机验证

```bash
cargo +stable test --locked
cargo +stable clippy --locked --all-targets -- -D warnings
```

Linux 单元测试会启动回环 HTTP 服务，使用临时测试密钥签名，在临时目录内验证下载和原子安装。错误架构、非 ELF 文件、被修改的缓存、伪造的签名、错误下载地址、降级和预发布都应保留原程序。测试不会打开真实的安装目标。

在独立图形会话中运行程序，可用以下命令检查 MPRIS。播放会调用实际的播放控制器，请先准备本地测试曲目。

```bash
playerctl --player=bili_music_core play-pause
playerctl --player=bili_music_core metadata
playerctl --player=bili_music_core position
playerctl --player=bili_music_core pause
```

- 在托盘可用和不可用的环境分别关闭窗口。检查托盘恢复、菜单退出、直接退出偏好和面板丢失后的恢复。
- 在窗口隐藏时测试媒体键与全局快捷键。更换快捷键，再打开设置确认配置和冲突提示。X11 下分别启用 Caps Lock 和 Num Lock，Wayland 下验证授权、取消和快捷键触发。
- 在桌面设置中切换浅色和深色，确认播放器同步变化。
- 在更新检查期间退出并确认无需等待网络超时。

## Linux x86_64 更新通道

客户端在启动约三秒后按偏好检查 [最新正式发布清单](https://github.com/wnfxsa1213/bili-music-core/releases/latest/download/latest-linux-x86_64.json)。尚无正式清单时检查会显示相应提示。没有清单、签名无效或网络失败都不会触发下载新的程序。仅提示模式可手动打开[发布页](https://github.com/wnfxsa1213/bili-music-core/releases)下载。

Linux 更新包必须使用规范的三段数字版本，版本号高于当前程序，地址必须属于本 fork 且符合下列命名。Ed25519 签名绑定 Linux x86_64 的独立标签、版本号和 SHA-256。下载先写临时文件，摘要一致后落盘。退出时会重新验签、核对版本和 ELF 架构，在程序同目录写入新文件并校验其摘要，最后原子替换。关闭到托盘不会触发安装。

静默安装限于当前用户主目录内的独立文件 `bili-music-core` 或 `bili-music-core-linux-x86_64`。文件与直接父目录必须归当前用户所有且不可由组或其他人写入。程序不会向系统目录提权安装，跳过 root、硬链接、常规 Cargo 构建路径和已被其他实例替换的目标。发行版包请使用原包管理器升级。

## 发布者操作

Linux 私钥默认位于 `~/.bili-music-core/linux-update.key`，权限为 600。仅在发布机上使用，请做加密离线备份。仓库只保存公钥。首次创建新通道可以使用 `cargo +stable run --locked --example update-keygen` 并将公钥写入 Linux 目标常量。已有通道不要重新生成密钥，已分发客户端无法验证新密钥。

1. 在 Cargo.toml 中递增三段式版本号，同步 Cargo.lock 并完成测试。确认工作树、版本号和准备发布的提交一致。
2. 在 Linux x86_64 上运行 `bash scripts/build-linux.sh`。需要 Python 3.11 或更高版本。脚本只在本机生成文件，并使用编译进客户端的公钥验签。
3. 确认 `dist/SHA256SUMS` 包含正确的包和清单摘要。为相同源码提交创建 `linux-vX.Y.Z` 正式发布，将 `bili-music-core-linux-x86_64`、`latest-linux-x86_64.json` 和 `SHA256SUMS` 原名上传至本 fork 并标为 Latest。请提供同版本完整源码，保留许可证与第三方声明。上游的 Windows 发布工作流以 v 开头的标签触发，Linux 使用 linux-v 前缀。
4. 在旧版本的隔离副本上验证仅提示、静默下载、退出替换及下次启动。预发布请勿标记 Latest。
