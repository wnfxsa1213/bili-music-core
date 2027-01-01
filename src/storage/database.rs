use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use rusqlite::{Connection, Transaction};

use crate::storage::migrations::{apply_migrations, latest_version};
use crate::storage::StorageError;

const BUSY_TIMEOUT: Duration = Duration::from_secs(5);

pub struct Database {
    conn: Mutex<Connection>,
    path: Option<PathBuf>,
    schema_version: i32,
}

impl Database {
    /// 打开（或创建）指定路径的数据库，创建父目录、配置 PRAGMA 并执行迁移。
    /// 已有数据库不会被覆盖，只执行尚未应用的增量迁移。
    pub fn open(path: impl AsRef<Path>) -> Result<Self, StorageError> {
        let path = path.as_ref().to_path_buf();
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent).map_err(|e| {
                StorageError::InvalidInput(format!(
                    "无法创建数据库目录 {}: {e}",
                    parent.display()
                ))
            })?;
        }

        let mut conn = Connection::open(&path)?;
        configure_connection(&conn, true)?;
        let schema_version = apply_migrations(&mut conn)?;
        if schema_version > latest_version() {
            return Err(StorageError::InvalidInput(format!(
                "数据库 schema 版本 v{schema_version} 高于当前程序支持的 v{}",
                latest_version()
            )));
        }
        Ok(Self {
            conn: Mutex::new(conn),
            path: Some(path),
            schema_version,
        })
    }

    /// 内存数据库，仅供测试与临时验证使用。
    pub fn open_in_memory() -> Result<Self, StorageError> {
        let mut conn = Connection::open_in_memory()?;
        configure_connection(&conn, false)?;
        let schema_version = apply_migrations(&mut conn)?;
        Ok(Self {
            conn: Mutex::new(conn),
            path: None,
            schema_version,
        })
    }

    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    pub fn schema_version(&self) -> i32 {
        self.schema_version
    }

    /// 在连接锁内执行操作；错误类型可由调用方指定（需可从 StorageError 转换）。
    pub fn with_conn<T, E: From<StorageError>>(
        &self,
        f: impl FnOnce(&Connection) -> Result<T, E>,
    ) -> Result<T, E> {
        let guard = self
            .conn
            .lock()
            .map_err(|_| E::from(StorageError::LockPoisoned))?;
        f(&guard)
    }

    /// 在单个事务中执行一组操作；闭包返回错误时事务回滚。
    pub fn transaction<T, E: From<StorageError>>(
        &self,
        f: impl FnOnce(&Transaction<'_>) -> Result<T, E>,
    ) -> Result<T, E> {
        let mut guard = self
            .conn
            .lock()
            .map_err(|_| E::from(StorageError::LockPoisoned))?;
        let tx = guard
            .transaction()
            .map_err(|e| E::from(StorageError::from(e)))?;
        let value = f(&tx)?;
        tx.commit()
            .map_err(|e| E::from(StorageError::from(e)))?;
        Ok(value)
    }
}

fn configure_connection(conn: &Connection, file_backed: bool) -> Result<(), StorageError> {
    conn.pragma_update(None, "foreign_keys", "ON")?;
    conn.busy_timeout(BUSY_TIMEOUT)?;
    conn.pragma_update(None, "synchronous", "NORMAL")?;
    if file_backed {
        let mode: String =
            conn.query_row("PRAGMA journal_mode = WAL", [], |row| row.get(0))?;
        if !mode.eq_ignore_ascii_case("wal") {
            return Err(StorageError::InvalidInput(format!(
                "无法启用 WAL 模式，当前 journal_mode={mode}"
            )));
        }
    }
    Ok(())
}

/// 用户数据目录下的音乐库。无法确定目录时不回退到安装位置。
pub fn default_database_path() -> Result<PathBuf, StorageError> {
    let root = crate::app_dirs::data_dir().map_err(StorageError::InvalidInput)?;
    Ok(root.join("library.db"))
}

/// 最新迁移版本号，供文档与测试核对。
pub fn expected_schema_version() -> i32 {
    latest_version()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_in_memory_enables_foreign_keys() {
        let db = Database::open_in_memory().unwrap();
        let enabled: i64 = db
            .with_conn(|conn| -> Result<i64, StorageError> {
                Ok(conn.query_row("PRAGMA foreign_keys", [], |r| r.get(0))?)
            })
            .unwrap();
        assert_eq!(enabled, 1);
        assert_eq!(db.schema_version(), latest_version());
    }

    #[test]
    fn default_path_uses_user_data_directory() {
        let path = default_database_path().unwrap();
        assert_eq!(path.file_name().unwrap(), "library.db");
        assert_eq!(
            path.parent().unwrap().file_name().unwrap(),
            "bili-music-core"
        );
        assert!(path.is_absolute());
    }
}
