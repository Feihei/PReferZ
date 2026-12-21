//! 跨进程文档锁（ADR-0009 / T1）：写权仲裁用 OS advisory 文件锁，落在 `.prz`
//! 旁的边车 `foo.prz.lock`，不锁 `.prz` 本体（Windows `LockFileEx` 是强制锁，
//! 跨句柄锁整文件可能与 SQLite 自己的读写互掐）。
//!
//! - 排他锁（[`DocLock::try_acquire_exclusive`]）：写权，由打开文档的 GUI / MCP
//!   会话持有到关闭或切文件；
//! - 共享锁（[`DocLock::try_acquire_shared`]）：只读事务用，与排他锁互斥、
//!   共享之间兼容。
//!
//! 锁句柄 Drop 时关闭，OS 自动释放（进程崩溃同样自愈），无需 pid 存活探测。
//! 锁文件内容（pid / 开始时间）只用于提示文案，是否持锁只看 OS 锁本身；任何
//! 代码都不删除锁文件（删锁 = 破坏锁）。Windows 上排他锁会挡住对锁文件内容的
//! 读取，此时 `holder` 为 `None`，调用方需准备通用提示文案。

use std::fs::{File, OpenOptions, TryLockError};
use std::io::{Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// 边车锁文件后缀：`foo.prz` → `foo.prz.lock`。
const LOCK_SUFFIX: &str = ".lock";

/// 写锁持有者提示信息（仅用于 UI 文案，不参与仲裁）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LockOwner {
    /// 持有进程 pid
    pub pid: u32,
    /// 获取锁时的 Unix 秒时间戳（0 = 未知）
    pub since_unix: u64,
}

impl std::fmt::Display for LockOwner {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "pid {} since {}", self.pid, self.since_unix)
    }
}

/// 获取锁失败的原因。
#[derive(Debug)]
pub enum DocLockError {
    /// 锁与另一持有者冲突（排他被占，或共享/排他互斥）
    Busy { holder: Option<LockOwner> },
    /// 打开或读写锁文件出错
    Io(std::io::Error),
}

impl std::fmt::Display for DocLockError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DocLockError::Busy { holder: Some(h) } => {
                write!(f, "document is locked by another process ({h})")
            }
            DocLockError::Busy { holder: None } => {
                write!(f, "document is locked by another process")
            }
            DocLockError::Io(e) => write!(f, "document lock I/O error: {e}"),
        }
    }
}

impl std::error::Error for DocLockError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            DocLockError::Io(e) => Some(e),
            DocLockError::Busy { .. } => None,
        }
    }
}

/// 已获取的文档锁。存活期间持续持锁；Drop 释放。
#[derive(Debug)]
pub struct DocLock {
    /// 锁句柄：持有即持锁，关闭句柄即释放（Drop 自动完成，无需显式 unlock）。
    _file: File,
    doc_path: PathBuf,
}

impl DocLock {
    /// `.prz` 路径 → 边车锁路径（原路径追加 `.lock`）。
    pub fn lock_path_for(doc_path: &Path) -> PathBuf {
        let mut s = doc_path.as_os_str().to_owned();
        s.push(LOCK_SUFFIX);
        PathBuf::from(s)
    }

    /// 尝试取排他锁（写权）。被占返回 [`DocLockError::Busy`]；拿到后在锁文件
    /// 写入 pid / 时间戳（仅作提示）。
    pub fn try_acquire_exclusive(doc_path: &Path) -> Result<Self, DocLockError> {
        let lock_path = Self::lock_path_for(doc_path);
        let mut file = open_lock_file(&lock_path)?;
        match file.try_lock() {
            Ok(()) => {}
            Err(TryLockError::WouldBlock) => {
                return Err(DocLockError::Busy {
                    holder: read_lock_owner_from(&lock_path),
                });
            }
            Err(TryLockError::Error(e)) => return Err(DocLockError::Io(e)),
        }
        write_owner(&mut file).map_err(DocLockError::Io)?;
        Ok(Self {
            _file: file,
            doc_path: doc_path.to_path_buf(),
        })
    }

    /// 尝试取共享锁（只读事务）。与排他锁互斥、共享之间兼容；不写锁文件内容。
    pub fn try_acquire_shared(doc_path: &Path) -> Result<Self, DocLockError> {
        let lock_path = Self::lock_path_for(doc_path);
        let file = open_lock_file(&lock_path)?;
        match file.try_lock_shared() {
            Ok(()) => {}
            Err(TryLockError::WouldBlock) => {
                return Err(DocLockError::Busy {
                    holder: read_lock_owner_from(&lock_path),
                });
            }
            Err(TryLockError::Error(e)) => return Err(DocLockError::Io(e)),
        }
        Ok(Self {
            _file: file,
            doc_path: doc_path.to_path_buf(),
        })
    }

    /// 本锁对应的文档路径。
    pub fn doc_path(&self) -> &Path {
        &self.doc_path
    }
}

/// 打开（必要时创建）锁文件。**不截断**：截断会把当前持有者写的提示信息冲掉。
fn open_lock_file(lock_path: &Path) -> Result<File, DocLockError> {
    OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(lock_path)
        .map_err(DocLockError::Io)
}

/// 在已持锁的句柄上写入提示信息（截断后重写）。
fn write_owner(file: &mut File) -> std::io::Result<()> {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let content = format!("pid={}\nsince={}\n", std::process::id(), now);
    file.set_len(0)?;
    file.seek(SeekFrom::Start(0))?;
    file.write_all(content.as_bytes())?;
    file.flush()
}

/// 尝试读取锁文件里的持有者提示（best-effort：文件缺失、内容损坏，或
/// Windows 上被排他锁挡住读取时一律返回 `None`）。
fn read_lock_owner_from(lock_path: &Path) -> Option<LockOwner> {
    let content = std::fs::read_to_string(lock_path).ok()?;
    parse_owner(&content)
}

fn parse_owner(content: &str) -> Option<LockOwner> {
    let mut pid = None;
    let mut since = 0u64;
    for line in content.lines() {
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        match key.trim() {
            "pid" => pid = value.trim().parse::<u32>().ok(),
            "since" => since = value.trim().parse::<u64>().unwrap_or(0),
            _ => {}
        }
    }
    pid.map(|pid| LockOwner {
        pid,
        since_unix: since,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 唯一临时文档路径（不引入 tempfile 依赖）。锁文件由被测代码创建。
    fn tmp_doc(tag: &str) -> PathBuf {
        let mut p = std::env::temp_dir();
        p.push(format!(
            "preferz_lock_test_{}_{}_{}.prz",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos(),
            tag
        ));
        p
    }

    fn cleanup(doc: &Path) {
        let _ = std::fs::remove_file(doc);
        let _ = std::fs::remove_file(DocLock::lock_path_for(doc));
    }

    #[test]
    fn lock_path_appends_suffix() {
        assert_eq!(
            DocLock::lock_path_for(Path::new("D:/tmp/Board.prz")),
            PathBuf::from("D:/tmp/Board.prz.lock")
        );
    }

    #[test]
    fn exclusive_blocks_second_handles_until_dropped() {
        let doc = tmp_doc("excl");
        let first = DocLock::try_acquire_exclusive(&doc).expect("首个排他锁应成功");
        assert_eq!(first.doc_path(), doc.as_path());

        // 同一进程内第二个句柄：OS 锁按句柄隔离，同样应冲突
        let second = DocLock::try_acquire_exclusive(&doc);
        assert!(
            matches!(second, Err(DocLockError::Busy { .. })),
            "排他锁持有期间第二个排他锁应 Busy"
        );
        // 排他持有期间共享锁也不可得
        let shared = DocLock::try_acquire_shared(&doc);
        assert!(
            matches!(shared, Err(DocLockError::Busy { .. })),
            "排他锁持有期间共享锁应 Busy"
        );

        drop(first);
        let again = DocLock::try_acquire_exclusive(&doc).expect("释放后可再获排他锁");
        drop(again);
        cleanup(&doc);
    }

    #[test]
    fn shared_locks_coexist_and_block_exclusive() {
        let doc = tmp_doc("shared");
        let r1 = DocLock::try_acquire_shared(&doc).expect("首个共享锁应成功");
        let r2 = DocLock::try_acquire_shared(&doc).expect("共享锁之间应兼容");
        assert_eq!(r2.doc_path(), doc.as_path());

        let ex = DocLock::try_acquire_exclusive(&doc);
        assert!(
            matches!(ex, Err(DocLockError::Busy { .. })),
            "共享锁持有期间排他锁应 Busy"
        );

        // 只释放一个共享锁：仍有共享持有者，排他仍不可得
        drop(r1);
        assert!(
            matches!(
                DocLock::try_acquire_exclusive(&doc),
                Err(DocLockError::Busy { .. })
            ),
            "仍有共享锁时应继续 Busy"
        );

        drop(r2);
        let ex = DocLock::try_acquire_exclusive(&doc).expect("共享锁全部释放后可获排他锁");
        drop(ex);
        cleanup(&doc);
    }

    #[test]
    fn busy_attempt_preserves_owner_hint_written_by_holder() {
        let doc = tmp_doc("owner");
        let first = DocLock::try_acquire_exclusive(&doc).expect("首个排他锁应成功");

        // 被占方的尝试不得截断/改写锁文件内容
        match DocLock::try_acquire_exclusive(&doc) {
            Err(DocLockError::Busy { holder }) => {
                // 非 Windows 可边持锁边读到提示；Windows 排他锁挡住读取 → None
                #[cfg(not(windows))]
                {
                    let h = holder.expect("非 Windows 应读到 holder 提示");
                    assert_eq!(h.pid, std::process::id());
                    assert!(h.since_unix > 0);
                }
                #[cfg(windows)]
                let _ = holder;
            }
            other => panic!(
                "第二次排他获取应 Busy，实际: {:?}",
                other.err().map(|e| e.to_string())
            ),
        }

        drop(first);
        let content = std::fs::read_to_string(DocLock::lock_path_for(&doc))
            .expect("锁文件应仍在（不得删除）");
        let parsed = parse_owner(&content).expect("锁文件应记录 pid/since");
        assert_eq!(parsed.pid, std::process::id());
        assert!(parsed.since_unix > 0);
        cleanup(&doc);
    }

    #[test]
    fn parse_owner_tolerates_unknown_lines_and_garbage() {
        assert_eq!(parse_owner(""), None);
        assert_eq!(parse_owner("pid=abc\n"), None);
        assert_eq!(
            parse_owner("garbage line\npid = 42 \nsince=99\n"),
            Some(LockOwner {
                pid: 42,
                since_unix: 99,
            })
        );
        // 缺 since 时按 0（未知）处理，但 pid 仍有效
        assert_eq!(
            parse_owner("pid=7\n"),
            Some(LockOwner {
                pid: 7,
                since_unix: 0,
            })
        );
    }
}
