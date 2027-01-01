use std::collections::HashSet;
use std::fs::{File, OpenOptions};
use std::io::{Seek, SeekFrom};
use std::path::PathBuf;
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};

use crate::cache::metadata;
use crate::cache::session::CacheWriteSession;
use crate::cache::sink::CacheSink;
use crate::cache::store::CacheStore;
use crate::cache::types::{
    CacheCommand, CacheEntry, CacheEntryStatus, CacheError, CacheEvent, CacheKey,
};
use crate::storage::{Database, StorageError, now_unix_seconds};

type Emitter = Arc<dyn Fn(CacheEvent) + Send + Sync>;

/// 缓存运行时：数据库元数据 + 本地文件存储 + 并发写入锁，供后台 worker 与播放线程共享。
pub struct CacheRuntime {
    db: Arc<Database>,
    store: CacheStore,
    active: Mutex<HashSet<CacheKey>>,
    emitter: Mutex<Option<Emitter>>,
    enqueue_tx: Mutex<Option<Sender<CacheCommand>>>,
}

impl CacheRuntime {
    pub fn new(db: Arc<Database>, store: CacheStore) -> Self {
        Self {
            db,
            store,
            active: Mutex::new(HashSet::new()),
            emitter: Mutex::new(None),
            enqueue_tx: Mutex::new(None),
        }
    }

    /// 独立连接默认数据库，并打开本地音频缓存。
    pub fn open_default() -> Result<Arc<Self>, CacheError> {
        let path = crate::storage::default_database_path()?;
        let db = Arc::new(Database::open(path)?);
        let store = CacheStore::open_default()?;
        Ok(Arc::new(Self::new(db, store)))
    }

    pub fn db(&self) -> &Arc<Database> {
        &self.db
    }

    pub fn store(&self) -> &CacheStore {
        &self.store
    }

    pub fn set_emitter(&self, emitter: impl Fn(CacheEvent) + Send + Sync + 'static) {
        if let Ok(mut slot) = self.emitter.lock() {
            *slot = Some(Arc::new(emitter));
        }
    }

    pub fn set_enqueue_sender(&self, sender: Option<Sender<CacheCommand>>) {
        if let Ok(mut slot) = self.enqueue_tx.lock() {
            *slot = sender;
        }
    }

    pub fn emit(&self, event: CacheEvent) {
        let emitter = self
            .emitter
            .lock()
            .ok()
            .and_then(|slot| slot.as_ref().map(Arc::clone));
        if let Some(emitter) = emitter {
            emitter(event);
        }
    }

    pub(crate) fn with_conn<T>(
        &self,
        f: impl FnOnce(&rusqlite::Connection) -> rusqlite::Result<T>,
    ) -> Result<T, CacheError> {
        self.db
            .with_conn(|conn| f(conn).map_err(StorageError::from))
            .map_err(CacheError::from)
    }

    pub fn entry(&self, key: &CacheKey) -> Option<CacheEntry> {
        self.with_conn(|conn| metadata::get_entry(conn, key))
            .ok()
            .flatten()
    }

    /// 已成功缓存且文件仍在时返回本地路径。
    pub fn ready_path(&self, key: &CacheKey) -> Option<PathBuf> {
        let entry = self.entry(key)?;
        if entry.status != CacheEntryStatus::Ready {
            return None;
        }
        let path = self.store.final_path(key).ok()?;
        if path.is_file() && self.store.final_exists(key) {
            Some(path)
        } else {
            None
        }
    }

    pub fn is_active(&self, key: &CacheKey) -> bool {
        self.active
            .lock()
            .map(|set| set.contains(key))
            .unwrap_or(false)
    }

    pub fn touch_played(&self, key: &CacheKey) {
        let now = now_unix_seconds();
        let _ = self.with_conn(|conn| metadata::touch_played(conn, key, now));
    }

    pub fn request_enqueue(&self, key: CacheKey) {
        let sender = self.enqueue_tx.lock().ok().and_then(|slot| slot.clone());
        if let Some(sender) = sender {
            let _ = sender.send(CacheCommand::EnqueueKeys(vec![key]));
        }
    }

    /// 占用写入锁并打开 `.part` 文件。已有写入者时返回 `Ok(None)`。
    pub fn acquire_write(
        self: &Arc<Self>,
        key: &CacheKey,
        truncate: bool,
    ) -> Result<Option<CacheWriteSession>, CacheError> {
        self.store.ensure_dir()?;
        let part_path = self.store.part_path(key)?;
        let final_path = self.store.final_path(key)?;
        {
            let mut active = self
                .active
                .lock()
                .map_err(|_| CacheError::Io("缓存写入锁状态异常".to_string()))?;
            if !active.insert(key.clone()) {
                return Ok(None);
            }
        }
        let opened = (|| -> Result<(File, u64), CacheError> {
            if truncate {
                let _ = std::fs::remove_file(&final_path);
            }
            let mut file = OpenOptions::new()
                .read(true)
                .write(true)
                .create(true)
                .truncate(false)
                .open(&part_path)?;
            let size = if truncate {
                file.set_len(0)?;
                file.seek(SeekFrom::Start(0))?;
                0
            } else {
                let len = file.metadata().map(|m| m.len()).unwrap_or(0);
                file.seek(SeekFrom::End(0))?;
                len
            };
            Ok((file, size))
        })();
        let (file, size) = match opened {
            Ok(value) => value,
            Err(err) => {
                self.release_active(key);
                return Err(err);
            }
        };
        let now = now_unix_seconds();
        if let Err(err) = self.with_conn(|conn| {
            metadata::set_status(
                conn,
                key,
                CacheEntryStatus::Caching,
                Some(size as i64),
                "",
                now,
            )
        }) {
            self.release_active(key);
            return Err(err);
        }
        self.emit(CacheEvent::EntryChanged {
            key: key.clone(),
            status: CacheEntryStatus::Caching,
            size: size as i64,
            error: String::new(),
        });
        Ok(Some(CacheWriteSession::new(
            Arc::clone(self),
            key.clone(),
            file,
            size,
        )))
    }

    pub(crate) fn release_active(&self, key: &CacheKey) {
        if let Ok(mut active) = self.active.lock() {
            active.remove(key);
        }
    }

    /// 为播放边下边播创建写缓存 sink；未启用、已缓存或已有写入者时返回 `None`。
    pub fn playback_sink(self: &Arc<Self>, key: &CacheKey) -> Option<Arc<CacheSink>> {
        if !self.is_enabled() {
            return None;
        }
        if self.ready_path(key).is_some() {
            return None;
        }
        match self.acquire_write(key, true) {
            Ok(Some(session)) => Some(Arc::new(CacheSink::new(Arc::new(session)))),
            Ok(None) => None,
            Err(err) => {
                eprintln!("[bili-music] 创建缓存写入失败: {err}");
                None
            }
        }
    }

    pub(crate) fn mark_failed(&self, key: &CacheKey, size: i64, message: &str) {
        let now = now_unix_seconds();
        let _ = self.with_conn(|conn| {
            metadata::set_status(
                conn,
                key,
                CacheEntryStatus::Failed,
                Some(size),
                message,
                now,
            )
        });
        self.emit(CacheEvent::EntryChanged {
            key: key.clone(),
            status: CacheEntryStatus::Failed,
            size,
            error: message.to_string(),
        });
        self.emit_summary();
    }

    pub(crate) fn mark_ready_and_enforce(&self, key: &CacheKey, size: i64) {
        let now = now_unix_seconds();
        let _ = self.with_conn(|conn| {
            metadata::set_status(conn, key, CacheEntryStatus::Ready, Some(size), "", now)
        });
        self.emit(CacheEvent::EntryChanged {
            key: key.clone(),
            status: CacheEntryStatus::Ready,
            size,
            error: String::new(),
        });
        self.enforce_limit(key);
        self.emit_summary();
    }
}
