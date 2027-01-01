//! 更新后台线程：执行清单检查与静默下载暂存，结果通过事件回到 UI 线程。

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender};
use std::thread::{self, JoinHandle};

use bili_music_core::update::{self, UpdateCheck, UpdateMode};

use crate::ui::model::{UpdateCommand, UpdateEvent};

/// 更新后台线程：独占网络请求与下载，不阻塞 UI 或数据库 worker。
pub(crate) struct UpdateWorker {
    sender: Option<Sender<UpdateCommand>>,
    join: Option<JoinHandle<()>>,
}

impl UpdateWorker {
    pub(crate) fn spawn_default(
        sender: Sender<UpdateCommand>,
        receiver: Receiver<UpdateCommand>,
        on_event: impl Fn(UpdateEvent) + Send + 'static,
    ) -> Self {
        let worker_sender = sender.clone();
        let join = thread::Builder::new()
            .name("bili-music-update".to_string())
            .spawn(move || {
                while let Ok(command) = receiver.recv() {
                    match command {
                        UpdateCommand::Check { mode } => {
                            let mut emit = |event: UpdateEvent| on_event(event);
                            run_check_default(mode, &mut emit);
                        }
                        UpdateCommand::Shutdown => break,
                    }
                }
            })
            .ok();
        Self {
            sender: Some(worker_sender),
            join,
        }
    }

    pub(crate) fn is_alive(&self) -> bool {
        self.join.is_some()
    }
}

impl Drop for UpdateWorker {
    fn drop(&mut self) {
        if let Some(sender) = &self.sender {
            let _ = sender.send(UpdateCommand::Shutdown);
        }
        self.sender = None;
        // 退出时无需等网络超时。只有完整验证后才会原子写入 Linux 更新清单。
        if let Some(join) = self.join.take()
            && (!cfg!(target_os = "linux") || join.is_finished())
        {
            let _ = join.join();
        }
    }
}

fn run_check_default(mode: UpdateMode, on_event: &mut impl FnMut(UpdateEvent)) {
    run_check_with(
        mode,
        update::check_for_update,
        |manifest, progress| {
            let dir = update::update_dir()?;
            #[cfg(target_os = "linux")]
            {
                update::stage_manifest(&dir, manifest, progress)
            }
            #[cfg(not(target_os = "linux"))]
            {
                let version = update::Version::parse(&manifest.version)
                    .ok_or_else(|| update::UpdateError::InvalidVersion(manifest.version.clone()))?;
                update::stage_update(&dir, &version, &manifest.url, &manifest.sha256, progress)
            }
        },
        on_event,
    );
}

/// 检查 + 按模式处理新版本的核心逻辑（可注入检查/暂存以便单测）。
fn run_check_with(
    mode: UpdateMode,
    check: impl FnOnce() -> Result<UpdateCheck, update::UpdateError>,
    mut stage: impl FnMut(
        &update::Manifest,
        &mut dyn FnMut(usize, Option<usize>),
    ) -> Result<PathBuf, update::UpdateError>,
    on_event: &mut impl FnMut(UpdateEvent),
) {
    let checked = match check() {
        Ok(checked) => checked,
        Err(err) => {
            on_event(UpdateEvent::Failed(err.to_string()));
            return;
        }
    };
    let UpdateCheck::Available { manifest, version } = checked else {
        on_event(UpdateEvent::UpToDate);
        return;
    };
    let version_text = format!("{}.{}.{}", version.major, version.minor, version.patch);
    match mode {
        UpdateMode::Off => {}
        UpdateMode::Notify => on_event(UpdateEvent::Available {
            version: version_text,
            notes: manifest.notes.clone(),
        }),
        UpdateMode::Silent => {
            on_event(UpdateEvent::Downloading {
                version: version_text.clone(),
                percent: 0,
            });
            let mut last_bucket: Option<u8> = Some(0);
            let result = stage(&manifest, &mut |received, total| {
                let Some(total) = total.filter(|total| *total > 0) else {
                    return;
                };
                let percent = ((received as u64 * 100) / total as u64).min(100) as u8;
                let bucket = percent / 5 * 5;
                if last_bucket != Some(bucket) {
                    last_bucket = Some(bucket);
                    on_event(UpdateEvent::Downloading {
                        version: version_text.clone(),
                        percent,
                    });
                }
            });
            match result {
                Ok(_) => on_event(UpdateEvent::Staged {
                    version: version_text,
                }),
                Err(err) => on_event(UpdateEvent::Failed(err.to_string())),
            }
        }
    }
}

#[cfg(test)]
#[path = "update_worker_tests.rs"]
mod tests;
