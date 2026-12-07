//! The update check: one trait for "give me the latest release JSON" (a fake in tests, GitHub in the app)
//! and `check_for_update`, which compares it with the running version. Tests never touch the network.

use std::future::Future;
use std::pin::Pin;
use std::time::Duration;

use crate::update_logic::{ReleaseInfo, is_newer, parse_release};

pub type SourceFuture = Pin<Box<dyn Future<Output = Result<String, String>> + Send>>;

pub trait ReleaseSource: Send + Sync {
    /// The body of the `releases/latest` answer.
    fn latest_release_json(&self) -> SourceFuture;
}

/// `Some(release)` only when it is newer than `current`.
pub async fn check_for_update(source: &dyn ReleaseSource, current: &str, os: &str, arch: &str, repo_url: &str) -> Result<Option<ReleaseInfo>, String> {
    let json = source.latest_release_json().await?;
    let release = parse_release(&json, os, arch, repo_url)?;
    Ok(is_newer(&release.version, current).then_some(release))
}

const TIMEOUT: Duration = Duration::from_secs(10);
/// The answer is a few KB; a bigger body is not a release listing.
const MAX_BODY: usize = 1024 * 1024;

/// GitHub Releases API over the HTTPS client the S3 SDK already links (rustls, no new dependency).
pub struct GithubSource {
    url: String,
}

impl GithubSource {
    /// `repo_url` is the repository page, `https://github.com/<owner>/<repo>`.
    pub fn new(repo_url: &str) -> Self {
        let path = repo_url.trim_end_matches('/').trim_start_matches("https://github.com/");
        Self { url: format!("https://api.github.com/repos/{path}/releases/latest") }
    }

    pub fn url(&self) -> &str {
        &self.url
    }
}

impl ReleaseSource for GithubSource {
    fn latest_release_json(&self) -> SourceFuture {
        let url = self.url.clone();
        Box::pin(async move { tokio::time::timeout(TIMEOUT, fetch(&url)).await.map_err(|_| "The update server did not answer in time.".to_string())? })
    }
}

/// The message for a non-200 answer. Redirects (301, 308: a renamed repository) are NOT followed: the check
/// ends as a quiet error (silent at launch, visible after a manual check) rather than letting the response
/// pick the next host. The fix for a renamed repository is a new release of the app with the new `REPO_URL`.
pub fn describe_status(status: u16) -> String {
    match status {
        404 => "No release has been published yet.".into(),
        301 | 302 | 307 | 308 => "The update server moved; update the app by hand from the releases page.".into(),
        other => format!("The update server answered {other}."),
    }
}

async fn fetch(url: &str) -> Result<String, String> {
    use aws_smithy_runtime_api::client::http::{HttpConnector, HttpConnectorSettings};
    use aws_smithy_runtime_api::client::orchestrator::HttpRequest;
    use aws_smithy_types::byte_stream::ByteStream;

    let unreachable = |_| "Could not reach the update server.".to_string();
    let connector = aws_smithy_http_client::default_connector(&HttpConnectorSettings::builder().build(), None).ok_or("No HTTPS client in this build.")?;
    let mut request = HttpRequest::get(url).map_err(unreachable)?;
    request.headers_mut().insert("user-agent", "s3-commander-update-check");
    request.headers_mut().insert("accept", "application/vnd.github+json");
    let response = connector.call(request).await.map_err(|_| "Could not reach the update server.".to_string())?;
    let status = response.status().as_u16();
    if status != 200 {
        return Err(describe_status(status));
    }
    let bytes = ByteStream::new(response.into_body()).collect().await.map_err(|_| "The update answer was cut off.".to_string())?.into_bytes();
    if bytes.len() > MAX_BODY {
        return Err("The update answer was too large.".into());
    }
    String::from_utf8(bytes.to_vec()).map_err(|_| "The update server sent an unreadable answer.".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fake(Result<String, String>);
    impl ReleaseSource for Fake {
        fn latest_release_json(&self) -> SourceFuture {
            let answer = self.0.clone();
            Box::pin(async move { answer })
        }
    }
    fn json(tag: &str) -> String {
        format!(r#"{{"tag_name":"{tag}","html_url":"https://github.com/o/r/releases/tag/{tag}","assets":[]}}"#)
    }
    fn run(source: Fake, current: &str) -> Result<Option<ReleaseInfo>, String> {
        tokio::runtime::Builder::new_current_thread().build().unwrap().block_on(check_for_update(&source, current, "macos", "aarch64", "https://github.com/o/r"))
    }

    #[test]
    fn a_newer_release_is_offered() {
        assert_eq!(run(Fake(Ok(json("v2.1.0"))), "2.0.0").unwrap().unwrap().version, "2.1.0");
    }

    #[test]
    fn the_same_or_an_older_release_is_not() {
        assert_eq!(run(Fake(Ok(json("v2.0.0"))), "2.0.0").unwrap(), None);
        assert_eq!(run(Fake(Ok(json("v1.9.0"))), "2.0.0").unwrap(), None);
    }

    #[test]
    fn source_and_parse_errors_pass_through() {
        assert_eq!(run(Fake(Err("offline".into())), "2.0.0").unwrap_err(), "offline");
        assert!(run(Fake(Ok("nope".into())), "2.0.0").is_err());
    }

    #[test]
    fn statuses_have_readable_messages_and_redirects_are_not_followed() {
        assert_eq!(describe_status(404), "No release has been published yet.");
        assert!(describe_status(301).contains("moved"));
        assert!(describe_status(308).contains("moved"));
        assert_eq!(describe_status(503), "The update server answered 503.");
    }

    #[test]
    fn the_github_source_asks_the_api_of_the_repository() {
        assert_eq!(GithubSource::new("https://github.com/o/r").url(), "https://api.github.com/repos/o/r/releases/latest");
        assert_eq!(GithubSource::new("https://github.com/o/r/").url(), "https://api.github.com/repos/o/r/releases/latest");
    }
}
