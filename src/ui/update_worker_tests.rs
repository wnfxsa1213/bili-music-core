use super::run_check_with;
use crate::ui::model::UpdateEvent;
use bili_music_core::update::{Manifest, UpdateCheck, UpdateError, UpdateMode, Version};

fn available() -> UpdateCheck {
    UpdateCheck::Available {
        manifest: Manifest {
            version: "0.2.0".into(),
            pub_date: String::new(),
            notes: "修复若干问题".into(),
            url: "https://github.com/bd-dxg/bili-music-core/releases/download/v0.2.0/app.exe"
                .into(),
            sha256: "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef".into(),
            signature: String::new(),
        },
        version: Version::parse("0.2.0").expect("新版本"),
    }
}

#[test]
fn up_to_date_emits_single_event() {
    let mut events = Vec::new();
    run_check_with(
        UpdateMode::Silent,
        || Ok(UpdateCheck::UpToDate),
        |_, _| panic!("无新版本不应下载"),
        &mut |event| events.push(event),
    );
    assert_eq!(events, vec![UpdateEvent::UpToDate]);
}

#[test]
fn notify_mode_reports_new_version_without_download() {
    let mut events = Vec::new();
    run_check_with(
        UpdateMode::Notify,
        || Ok(available()),
        |_, _| panic!("仅提示模式不应下载"),
        &mut |event| events.push(event),
    );
    assert_eq!(
        events,
        vec![UpdateEvent::Available {
            version: "0.2.0".into(),
            notes: "修复若干问题".into(),
        }]
    );
}

#[test]
fn silent_mode_downloads_throttled_progress_and_stages() {
    let mut events = Vec::new();
    run_check_with(
        UpdateMode::Silent,
        || Ok(available()),
        |manifest, progress| {
            let version = &Version::parse(&manifest.version).unwrap();
            let url = &manifest.url;
            let sha = &manifest.sha256;
            assert_eq!(version, &Version::parse("0.2.0").unwrap());
            assert!(url.ends_with("app.exe"));
            assert!(sha.starts_with("012345"));
            for received in [0usize, 25, 50, 75, 100] {
                progress(received, Some(100));
            }
            Ok(std::path::PathBuf::from("staged.exe"))
        },
        &mut |event| events.push(event),
    );
    let downloading: Vec<u8> = events
        .iter()
        .filter_map(|event| match event {
            UpdateEvent::Downloading { percent, .. } => Some(*percent),
            _ => None,
        })
        .collect();
    assert_eq!(downloading.first(), Some(&0), "开始下载应先提示 0%");
    assert!(
        downloading.windows(2).all(|pair| pair[0] <= pair[1]),
        "进度应单调"
    );
    assert_eq!(downloading.last(), Some(&100));
    assert!(downloading.len() < 10, "进度应按 5% 粒度节流");
    assert_eq!(
        events.last(),
        Some(&UpdateEvent::Staged {
            version: "0.2.0".into()
        })
    );
}

#[test]
fn silent_mode_stage_failure_emits_failed() {
    let mut events = Vec::new();
    run_check_with(
        UpdateMode::Silent,
        || Ok(available()),
        |_, _| {
            Err(UpdateError::Staging(
                "版本 0.2.0 曾更新失败，已跳过".to_string(),
            ))
        },
        &mut |event| events.push(event),
    );
    match events.last() {
        Some(UpdateEvent::Failed(message)) => assert!(message.contains("跳过")),
        other => panic!("应以失败结束：{other:?}"),
    }
}

#[test]
fn check_error_emits_failed() {
    let mut events = Vec::new();
    run_check_with(
        UpdateMode::Notify,
        || Err(UpdateError::Download("模拟断网".to_string())),
        |_, _| panic!("检查失败不应下载"),
        &mut |event| events.push(event),
    );
    match events.as_slice() {
        [UpdateEvent::Failed(message)] => assert!(message.contains("模拟断网")),
        other => panic!("应只发出失败事件：{other:?}"),
    }
}

#[test]
fn off_mode_ignores_available() {
    let mut events = Vec::new();
    run_check_with(
        UpdateMode::Off,
        || Ok(available()),
        |_, _| panic!("关闭模式不应下载"),
        &mut |event| events.push(event),
    );
    assert!(events.is_empty());
}
