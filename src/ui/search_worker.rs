use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender};
use std::thread::{self, JoinHandle};

use tokio::sync::watch;

use bili_music_core::bilibili::{BilibiliClient, VideoCard, VideoInput, parse_video_input};

use crate::ui::error::bilibili_error;
use crate::ui::model::{SearchCommand, SearchEvent, UiError};

/// 搜索数据源抽象：真实实现走 B 站客户端，测试可注入假数据源。
pub(crate) trait SearchSource: Send {
    fn search(&self, input: &str) -> Result<Vec<VideoCard>, UiError>;
}

/// 独立搜索线程：持有 Tokio 运行时与 B 站客户端，避免网络搜索阻塞 UI 或数据库 worker。
pub(crate) struct SearchWorker {
    sender: Option<Sender<SearchCommand>>,
    cancel: watch::Sender<bool>,
    join: Option<JoinHandle<()>>,
}

impl SearchWorker {
    pub(crate) fn spawn_default(
        sender: Sender<SearchCommand>,
        receiver: Receiver<SearchCommand>,
        on_event: impl Fn(SearchEvent) + Send + 'static,
    ) -> Self {
        Self::spawn_source(
            BilibiliSearchSource::create,
            sender,
            receiver,
            Box::new(on_event),
        )
    }

    #[cfg(test)]
    pub(crate) fn spawn_with(
        source: Box<dyn SearchSource>,
        sender: Sender<SearchCommand>,
        receiver: Receiver<SearchCommand>,
        on_event: impl Fn(SearchEvent) + Send + 'static,
    ) -> Self {
        Self::spawn_source(move |_| Ok(source), sender, receiver, Box::new(on_event))
    }

    fn spawn_source(
        factory: impl FnOnce(watch::Receiver<bool>) -> Result<Box<dyn SearchSource>, UiError>
        + Send
        + 'static,
        sender: Sender<SearchCommand>,
        receiver: Receiver<SearchCommand>,
        on_event: Box<dyn Fn(SearchEvent) + Send + 'static>,
    ) -> Self {
        let (cancel, shutdown) = watch::channel(false);
        let worker_sender = sender.clone();
        let join = thread::Builder::new()
            .name("bili-music-search".to_string())
            .spawn(move || {
                // 懒初始化：首次搜索时才创建 Tokio runtime 与 B 站 HTTP 客户端。
                let mut factory = Some(factory);
                let mut source: Option<Result<Box<dyn SearchSource>, UiError>> = None;
                while let Ok(command) = receiver.recv() {
                    match command {
                        SearchCommand::Search { token, input } => {
                            if *shutdown.borrow() {
                                break;
                            }
                            let source = source.get_or_insert_with(|| {
                                factory
                                    .take()
                                    .map(|create| create(shutdown.clone()))
                                    .unwrap_or_else(|| {
                                        Err(UiError {
                                            message: "搜索服务不可用，请重启应用".to_string(),
                                        })
                                    })
                            });
                            let result = match source {
                                Ok(source) => source.search(&input),
                                Err(err) => Err(err.clone()),
                            };
                            if *shutdown.borrow() {
                                break;
                            }
                            on_event(SearchEvent::Results { token, result });
                        }
                        SearchCommand::Shutdown => break,
                    }
                }
            })
            .ok();
        Self {
            sender: Some(worker_sender),
            cancel,
            join,
        }
    }

    pub(crate) fn is_alive(&self) -> bool {
        self.join.is_some()
    }
}

impl Drop for SearchWorker {
    fn drop(&mut self) {
        // 队列消息只能唤醒空闲线程，另行取消正在等待网络的搜索。
        let _ = self.cancel.send(true);
        if let Some(sender) = &self.sender {
            let _ = sender.send(SearchCommand::Shutdown);
        }
        self.sender = None;
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

struct BilibiliSearchSource {
    runtime: tokio::runtime::Runtime,
    client: Arc<BilibiliClient>,
    shutdown: watch::Receiver<bool>,
}

impl BilibiliSearchSource {
    fn create(shutdown: watch::Receiver<bool>) -> Result<Box<dyn SearchSource>, UiError> {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|_| UiError {
                message: "无法启动搜索服务，请重启应用".to_string(),
            })?;
        let client =
            BilibiliClient::new(None).map_err(|err| bilibili_error(err, "初始化 B 站搜索"))?;
        Ok(Box::new(Self {
            runtime,
            client: Arc::new(client),
            shutdown,
        }))
    }

    async fn query(&self, input: &str) -> Result<Vec<VideoCard>, UiError> {
        let result = match parse_video_input(input) {
            VideoInput::Keyword(keyword) => self.client.search_video_cards(&keyword).await,
            // 裸 BV 号：多 P 视频展开成多首供用户勾选。
            VideoInput::Bvid(bvid) => self.client.video_cards(&bvid).await,
            // 带 p= 的链接：直接定位到该分 P，只返回这一首。
            VideoInput::BvidPage { bvid, page } => self
                .client
                .video_card_at(&bvid, Some(page))
                .await
                .map(|card| vec![card]),
            VideoInput::ShortLink(link) => match self.client.resolve_short_bvid(&link).await {
                Ok(bvid) => self.client.video_cards(&bvid).await,
                Err(err) => Err(err),
            },
            VideoInput::Invalid(message) => return Err(UiError { message }),
        };
        result.map_err(|err| bilibili_error(err, "搜索歌曲"))
    }
}

impl SearchSource for BilibiliSearchSource {
    fn search(&self, input: &str) -> Result<Vec<VideoCard>, UiError> {
        let mut shutdown = self.shutdown.clone();
        self.runtime.block_on(async {
            tokio::select! {
                biased;
                _ = shutdown.wait_for(|stop| *stop) => Err(UiError { message: "搜索已取消".into() }),
                result = self.query(input) => result,
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;
    use std::time::Duration;

    #[test]
    fn dropping_worker_interrupts_pending_search_without_sending_results() {
        struct Pending(watch::Receiver<bool>, Sender<()>, Sender<()>);
        impl SearchSource for Pending {
            fn search(&self, _: &str) -> Result<Vec<VideoCard>, UiError> {
                self.1.send(()).unwrap();
                let mut shutdown = self.0.clone();
                let runtime = tokio::runtime::Builder::new_current_thread()
                    .enable_time()
                    .build()
                    .unwrap();
                runtime.block_on(async {
                    tokio::time::timeout(Duration::from_secs(3), shutdown.wait_for(|stop| *stop))
                        .await
                        .expect("search was not cancelled")
                        .unwrap();
                });
                self.2.send(()).unwrap();
                Ok(vec![])
            }
        }
        let (tx, rx) = mpsc::channel();
        let (started, ready) = mpsc::channel();
        let (cancelled, observed) = mpsc::channel();
        let (output, events) = mpsc::channel();
        let worker = SearchWorker::spawn_source(
            move |stop| Ok(Box::new(Pending(stop, started, cancelled))),
            tx.clone(),
            rx,
            Box::new(move |event| output.send(event).unwrap()),
        );
        tx.send(SearchCommand::Search {
            token: 1,
            input: "test".into(),
        })
        .unwrap();
        ready.recv_timeout(Duration::from_secs(3)).unwrap();
        drop(worker);
        observed.try_recv().expect("搜索线程未收到退出信号");
        assert!(matches!(
            events.try_recv(),
            Err(mpsc::TryRecvError::Disconnected)
        ));
    }
}
