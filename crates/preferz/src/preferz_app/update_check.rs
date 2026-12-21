//! 检查最新版本（「关于」窗口手动触发）。
//!
//! 零新依赖：调用系统自带 `curl` 访问 GitHub Releases API，再用已有的
//! `serde_json` 解析 `tag_name`。只在用户点击「检查更新」时联网，不自动轮询。

use std::cmp::Ordering;

/// GitHub 最新 release API（`Feihei/PReferZ`）。
const LATEST_RELEASE_API: &str = "https://api.github.com/repos/Feihei/PReferZ/releases/latest";

/// 「关于」窗口的检查更新状态。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum UpdateStatus {
    Idle,
    Checking,
    /// 已是最新版本（附带远端 tag）。
    UpToDate(String),
    /// 发现新版本（附带远端 tag）。
    Available(String),
    /// 检查失败（错误详情）。
    Failed(String),
}

/// 拉取最新 release 的 tag（如 `v0.8.0`）。阻塞调用，应在后台线程执行。
pub(crate) fn fetch_latest_release_tag() -> Result<String, String> {
    let mut cmd = std::process::Command::new("curl");
    cmd.args([
        "-fsSL",
        "--max-time",
        "10",
        "-H",
        "User-Agent: PReferZ",
        "-H",
        "Accept: application/vnd.github+json",
        LATEST_RELEASE_API,
    ]);
    // GUI 是 windows 子系统，不加 CREATE_NO_WINDOW 会闪一个黑框。
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let output = cmd
        .output()
        .map_err(|e| format!("failed to run curl: {e}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("request failed: {}", stderr.trim()));
    }
    let body = String::from_utf8_lossy(&output.stdout);
    parse_latest_tag(&body)
}

/// 从 GitHub API 响应 JSON 中取 `tag_name`。
fn parse_latest_tag(body: &str) -> Result<String, String> {
    let value: serde_json::Value =
        serde_json::from_str(body).map_err(|e| format!("invalid response: {e}"))?;
    value
        .get("tag_name")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .ok_or_else(|| "response missing tag_name".to_string())
}

/// 解析语义化版本号（可带前导 `v`、可缺 minor/patch、可带 `-pre`）。
fn parse_version(s: &str) -> Option<(u64, u64, u64, Option<&str>)> {
    let s = s.trim();
    let s = s
        .strip_prefix('v')
        .or_else(|| s.strip_prefix('V'))
        .unwrap_or(s);
    let (core, pre) = match s.split_once('-') {
        Some((core, pre)) => (core, Some(pre)),
        None => (s, None),
    };
    let core = core.split('+').next().unwrap_or(core);
    let pre = pre.map(|p| p.split('+').next().unwrap_or(p));
    let mut parts = core.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next().unwrap_or("0").parse().ok()?;
    let patch = parts.next().unwrap_or("0").parse().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some((major, minor, patch, pre))
}

/// 比较两个版本号：`latest` 相对 `current` 的大小。解析失败返回 `None`。
///
/// 核心版本号逐段数值比较；核心相同时，正式版 > 预发布版，两个预发布版
/// 按标识串字典序比较（足够覆盖 `beta.1`/`rc.1` 这类常见 tag）。
pub(crate) fn compare_versions(latest: &str, current: &str) -> Option<Ordering> {
    let (la, lb, lc, lpre) = parse_version(latest)?;
    let (ca, cb, cc, cpre) = parse_version(current)?;
    let core = (la, lb, lc).cmp(&(ca, cb, cc));
    if core != Ordering::Equal {
        return Some(core);
    }
    Some(match (lpre, cpre) {
        (None, None) => Ordering::Equal,
        (None, Some(_)) => Ordering::Greater,
        (Some(_), None) => Ordering::Less,
        (Some(x), Some(y)) => x.cmp(y),
    })
}

/// 远端版本是否比当前版本新；任一版本解析失败返回 `None`。
pub(crate) fn is_newer(latest: &str, current: &str) -> Option<bool> {
    compare_versions(latest, current).map(|o| o == Ordering::Greater)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_semver_tags() {
        assert_eq!(compare_versions("v0.8.0", "0.7.0"), Some(Ordering::Greater));
        assert_eq!(compare_versions("v0.7.1", "0.7.0"), Some(Ordering::Greater));
        assert_eq!(compare_versions("v0.7.0", "0.7.0"), Some(Ordering::Equal));
        assert_eq!(compare_versions("0.7", "0.7.0"), Some(Ordering::Equal));
        assert_eq!(compare_versions("v0.6.9", "0.7.0"), Some(Ordering::Less));
        assert_eq!(
            compare_versions("v0.7.0-beta.1", "0.7.0"),
            Some(Ordering::Less)
        );
        assert_eq!(
            compare_versions("v0.7.0", "0.7.0-beta.1"),
            Some(Ordering::Greater)
        );
        assert_eq!(compare_versions("not-a-version", "0.7.0"), None);
        assert_eq!(is_newer("v0.8.0", "0.7.0"), Some(true));
        assert_eq!(is_newer("v0.7.0", "0.7.0"), Some(false));
    }

    #[test]
    fn parses_tag_name_from_release_json() {
        let body = r#"{"tag_name":"v0.8.1","name":"v0.8.1"}"#;
        assert_eq!(parse_latest_tag(body).as_deref(), Ok("v0.8.1"));
        assert!(parse_latest_tag(r#"{"name":"missing tag"}"#).is_err());
        assert!(parse_latest_tag("not json").is_err());
    }
}
