use std::time::Duration;

use semver::Version;
use serde::Deserialize;

const RELEASES_URL: &str =
    "https://api.github.com/repos/vigovlugt/connectcomputer/releases?per_page=20";
const USER_AGENT: &str = concat!("connectcomputer/", env!("CARGO_PKG_VERSION"));
const TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Debug, thiserror::Error)]
pub enum UpdateError {
    #[error("failed to fetch releases")]
    Http(#[from] reqwest::Error),
    #[error("invalid version")]
    Version(#[from] semver::Error),
}

#[derive(Debug, Clone)]
pub struct Update {
    pub current: Version,
    pub latest: Version,
    pub url: String,
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    html_url: String,
    draft: bool,
    prerelease: bool,
}

pub fn current_version() -> Version {
    Version::parse(env!("CARGO_PKG_VERSION")).expect("crate version is valid semver")
}

pub async fn check_for_update() -> Result<Option<Update>, UpdateError> {
    let _ = rustls::crypto::ring::default_provider().install_default();
    let releases: Vec<Release> = reqwest::Client::builder()
        .user_agent(USER_AGENT)
        .timeout(TIMEOUT)
        .build()?
        .get(RELEASES_URL)
        .header("Accept", "application/vnd.github+json")
        .header("X-GitHub-Api-Version", "2022-11-28")
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    Ok(newer_release(&current_version(), releases))
}

fn newer_release(current: &Version, releases: Vec<Release>) -> Option<Update> {
    let include_prereleases = !current.pre.is_empty();
    releases
        .into_iter()
        .filter(|release| !release.draft && (include_prereleases || !release.prerelease))
        .filter_map(|release| {
            let tag = release
                .tag_name
                .strip_prefix('v')
                .unwrap_or(&release.tag_name);
            Version::parse(tag)
                .ok()
                .map(|version| (version, release.html_url))
        })
        .filter(|(version, _)| include_prereleases || version.pre.is_empty())
        .max_by(|(a, _), (b, _)| a.cmp(b))
        .filter(|(version, _)| version > current)
        .map(|(latest, url)| Update {
            current: current.clone(),
            latest,
            url,
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release(tag: &str, draft: bool, prerelease: bool) -> Release {
        Release {
            tag_name: tag.into(),
            html_url: format!("https://example.com/{tag}"),
            draft,
            prerelease,
        }
    }

    fn version(text: &str) -> Version {
        Version::parse(text).unwrap()
    }

    #[test]
    fn finds_newest_stable_release() {
        let releases = vec![
            release("v0.2.0", false, false),
            release("v0.10.0", false, false),
            release("v0.9.0", false, false),
        ];
        let update = newer_release(&version("0.1.0"), releases).unwrap();
        assert_eq!(update.latest, version("0.10.0"));
        assert_eq!(update.url, "https://example.com/v0.10.0");
    }

    #[test]
    fn none_when_up_to_date() {
        let releases = vec![
            release("v0.1.0", false, false),
            release("v0.0.9", false, false),
        ];
        assert!(newer_release(&version("0.1.0"), releases).is_none());
    }

    #[test]
    fn skips_drafts_and_invalid_tags() {
        let releases = vec![
            release("v0.3.0", true, false),
            release("nightly", false, false),
            release("v0.2.0", false, false),
        ];
        let update = newer_release(&version("0.1.0"), releases).unwrap();
        assert_eq!(update.latest, version("0.2.0"));
    }

    #[test]
    fn stable_ignores_prereleases() {
        let releases = vec![
            release("v0.3.0-rc.1", false, true),
            release("v0.2.0", false, false),
        ];
        let update = newer_release(&version("0.1.0"), releases).unwrap();
        assert_eq!(update.latest, version("0.2.0"));
    }

    #[test]
    fn prerelease_considers_prereleases() {
        let releases = vec![
            release("v0.3.0-rc.2", false, true),
            release("v0.2.0", false, false),
        ];
        let update = newer_release(&version("0.3.0-rc.1"), releases).unwrap();
        assert_eq!(update.latest, version("0.3.0-rc.2"));
    }

    #[test]
    fn prerelease_upgrades_to_final() {
        let releases = vec![release("v0.3.0", false, false)];
        let update = newer_release(&version("0.3.0-rc.1"), releases).unwrap();
        assert_eq!(update.latest, version("0.3.0"));
    }
}
