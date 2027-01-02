use std::time::Duration;

use serde::Deserialize;

use crate::error::AppError;
use crate::models::UpdateCheckResult;

/// 仓库发布页（暂无 Release 时也用于“查看发布页”）
pub const RELEASES_PAGE_URL: &str = "https://github.com/BUGJI/Imagin/releases";
/// GitHub 最新已发布（非 draft / 非 prerelease）Release
const RELEASES_LATEST_API_URL: &str = "https://api.github.com/repos/BUGJI/Imagin/releases/latest";

#[derive(Debug, Deserialize)]
struct GithubRelease {
    tag_name: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    html_url: Option<String>,
    #[serde(default)]
    published_at: Option<String>,
    #[serde(default)]
    draft: Option<bool>,
    #[serde(default)]
    prerelease: Option<bool>,
}

#[derive(Debug, Deserialize)]
struct GithubError {
    #[serde(default)]
    message: Option<String>,
}

/// 解析 `vX.X.X`（也兼容不带 `v` 的 X.X.X）版本号，忽略预发布 / 构建元数据后缀
fn parse_version(raw: &str) -> Option<(u64, u64, u64)> {
    let trimmed = raw.trim();
    let without_v = trimmed
        .strip_prefix('v')
        .or_else(|| trimmed.strip_prefix('V'))
        .unwrap_or(trimmed);
    let core = without_v.split(['-', '+']).next()?;
    let mut parts = core.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next()?.parse().ok()?;
    let patch = parts.next()?.parse().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some((major, minor, patch))
}

/// 校验外部打开的链接仅指向 Imagin 仓库的 Release 页面
pub fn is_release_url(url: &str) -> bool {
    let Some(rest) = url.strip_prefix(RELEASES_PAGE_URL) else {
        return false;
    };
    let allowed_tail =
        rest.is_empty() || rest.starts_with('/') || rest.starts_with('?') || rest.starts_with('#');
    allowed_tail && url.len() <= 2048 && !url.chars().any(|c| c.is_whitespace() || c.is_control())
}

/// 允许由系统浏览器打开的文档等外部链接：仅限 https，且不能携带用户信息。
pub fn is_web_url(url: &str) -> bool {
    if url.len() > 2048 || url.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return false;
    }
    let Some(rest) = url.strip_prefix("https://") else {
        return false;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty() || authority.contains('@') {
        return false;
    }
    let host = authority.split(':').next().unwrap_or("");
    !host.is_empty() && !host.starts_with('.') && !host.ends_with('.')
}

fn empty_result(current_version: &str) -> UpdateCheckResult {
    UpdateCheckResult {
        current_version: current_version.to_string(),
        latest_version: None,
        latest_tag: None,
        update_available: false,
        release_name: None,
        release_url: RELEASES_PAGE_URL.to_string(),
        published_at: None,
    }
}

fn build_result(
    current_version: &str,
    release: Option<GithubRelease>,
) -> Result<UpdateCheckResult, AppError> {
    let Some(release) = release else {
        return Ok(empty_result(current_version));
    };
    // /releases/latest 本身不会返回草稿或预发布，这里再防御性过滤一次
    if release.draft.unwrap_or(false) || release.prerelease.unwrap_or(false) {
        return Ok(empty_result(current_version));
    }

    let tag = release.tag_name.trim().to_string();
    let latest =
        parse_version(&tag).ok_or_else(|| AppError::with_detail("invalidReleaseTag", &tag))?;
    let current = parse_version(current_version)
        .ok_or_else(|| AppError::with_detail("invalidCurrentVersion", current_version))?;

    let latest_version = tag
        .strip_prefix('v')
        .or_else(|| tag.strip_prefix('V'))
        .unwrap_or(&tag)
        .to_string();
    let release_url = release
        .html_url
        .filter(|url| is_release_url(url))
        .unwrap_or_else(|| RELEASES_PAGE_URL.to_string());
    let release_name = release
        .name
        .map(|name| name.trim().to_string())
        .filter(|name| !name.is_empty());

    Ok(UpdateCheckResult {
        current_version: current_version.to_string(),
        latest_version: Some(latest_version),
        latest_tag: Some(tag),
        update_available: latest > current,
        release_name,
        release_url,
        published_at: release.published_at,
    })
}

async fn fetch_latest_release(current_version: &str) -> Result<Option<GithubRelease>, AppError> {
    let client = reqwest::Client::builder()
        .user_agent(format!("Imagin/{current_version}"))
        .connect_timeout(Duration::from_secs(5))
        .timeout(Duration::from_secs(10))
        .build()
        .map_err(|e| AppError::with_detail("updaterInitFailed", e))?;

    let response = client
        .get(RELEASES_LATEST_API_URL)
        .header(reqwest::header::ACCEPT, "application/vnd.github+json")
        .header("X-GitHub-Api-Version", "2022-11-28")
        .send()
        .await
        .map_err(|e| AppError::with_detail("githubConnectFailed", e))?;

    let status = response.status();
    if status == reqwest::StatusCode::NOT_FOUND {
        return Ok(None);
    }
    if !status.is_success() {
        let message = response
            .json::<GithubError>()
            .await
            .ok()
            .and_then(|err| err.message)
            .filter(|message| !message.is_empty());
        let detail = match message {
            Some(message) => format!("{}: {message}", status.as_u16()),
            None => status.as_u16().to_string(),
        };
        return Err(AppError::with_detail("githubApiFailed", detail));
    }

    response
        .json::<GithubRelease>()
        .await
        .map(Some)
        .map_err(|e| AppError::with_detail("parseReleaseFailed", e))
}

/// 检测远端最新 Release 是否比当前版本更新
pub async fn check_for_update(current_version: &str) -> Result<UpdateCheckResult, AppError> {
    let release = fetch_latest_release(current_version).await?;
    build_result(current_version, release)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release(tag: &str) -> GithubRelease {
        GithubRelease {
            tag_name: tag.to_string(),
            name: Some(format!("Imagin {tag}")),
            html_url: Some(format!(
                "https://github.com/BUGJI/Imagin/releases/tag/{tag}"
            )),
            published_at: Some("2026-01-01T00:00:00Z".to_string()),
            draft: None,
            prerelease: None,
        }
    }

    #[test]
    fn parses_v_prefixed_and_plain_versions() {
        assert_eq!(parse_version("v0.2.0"), Some((0, 2, 0)));
        assert_eq!(parse_version("V1.2.3"), Some((1, 2, 3)));
        assert_eq!(parse_version("10.0.1"), Some((10, 0, 1)));
        assert_eq!(parse_version("v0.2.0-beta.1+build"), Some((0, 2, 0)));
        assert_eq!(parse_version("v0.2"), None);
        assert_eq!(parse_version("v0.2.0.1"), None);
        assert_eq!(parse_version("latest"), None);
    }

    #[test]
    fn reports_update_when_remote_version_is_newer() {
        let result = build_result("0.1.0", Some(release("v0.2.0"))).unwrap();
        assert!(result.update_available);
        assert_eq!(result.current_version, "0.1.0");
        assert_eq!(result.latest_version.as_deref(), Some("0.2.0"));
        assert_eq!(result.latest_tag.as_deref(), Some("v0.2.0"));
        assert_eq!(
            result.release_url,
            "https://github.com/BUGJI/Imagin/releases/tag/v0.2.0"
        );
    }

    #[test]
    fn compares_version_components_numerically() {
        assert!(
            build_result("0.9.0", Some(release("v0.10.0")))
                .unwrap()
                .update_available
        );
        assert!(
            !build_result("0.10.0", Some(release("v0.9.0")))
                .unwrap()
                .update_available
        );
        assert!(
            !build_result("0.2.0", Some(release("v0.2.0")))
                .unwrap()
                .update_available
        );
    }

    #[test]
    fn treats_missing_release_as_up_to_date_without_latest() {
        let result = build_result("0.1.0", None).unwrap();
        assert!(!result.update_available);
        assert!(result.latest_version.is_none());
        assert_eq!(result.release_url, RELEASES_PAGE_URL);
    }

    #[test]
    fn ignores_draft_or_prerelease_payloads() {
        let mut draft = release("v0.2.0");
        draft.draft = Some(true);
        let result = build_result("0.1.0", Some(draft)).unwrap();
        assert!(!result.update_available);
        assert!(result.latest_version.is_none());

        let mut pre = release("v0.2.0");
        pre.prerelease = Some(true);
        let result = build_result("0.1.0", Some(pre)).unwrap();
        assert!(!result.update_available);
        assert!(result.latest_version.is_none());
    }

    #[test]
    fn rejects_malformed_remote_tag() {
        let err = build_result("0.1.0", Some(release("nightly"))).unwrap_err();
        assert_eq!(err.code, "invalidReleaseTag");
    }

    #[test]
    fn falls_back_to_releases_page_for_disallowed_release_url() {
        let mut item = release("v0.2.0");
        item.html_url = Some("https://example.com/evil".to_string());
        let result = build_result("0.1.0", Some(item)).unwrap();
        assert_eq!(result.release_url, RELEASES_PAGE_URL);
    }

    #[test]
    fn only_allows_imagin_release_urls() {
        assert!(is_release_url(RELEASES_PAGE_URL));
        assert!(is_release_url(
            "https://github.com/BUGJI/Imagin/releases/tag/v0.2.0"
        ));
        assert!(!is_release_url(
            "https://github.com/BUGJI/Imagin/releases-evil"
        ));
        assert!(!is_release_url("https://example.com"));
        assert!(!is_release_url(
            "https://github.com/BUGJI/Imagin/releases/tag/v0.2.0\n"
        ));
    }

    #[test]
    fn only_allows_https_web_urls() {
        assert!(is_web_url("https://huggingface.co/example/model"));
        assert!(is_web_url("https://docs.example.com:8443/guide?x=1#intro"));
        assert!(!is_web_url("http://example.com"));
        assert!(!is_web_url("javascript:alert(1)"));
        assert!(!is_web_url("https://"));
        assert!(!is_web_url("https:///path"));
        assert!(!is_web_url("https://user@example.com"));
        assert!(!is_web_url("https://example.com/a b"));
        assert!(!is_web_url("https://example.com/\n"));
        assert!(!is_web_url("https://.example.com"));
        assert!(!is_web_url("https://example.com."));
    }
}
