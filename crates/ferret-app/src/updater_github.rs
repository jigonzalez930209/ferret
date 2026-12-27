//! The GitHub releases update channel (with Atom feed fallback on API rate-limit).
use ferret_core::i18n::tr;
use ferret_core::trf;
use std::cmp::Ordering;
use std::time::Duration;

use serde::Deserialize;

use super::{UpdateManifest, parse_manifest, parse_version, validate_url, version_is_newer};

/// The default update channel: the repository's GitHub releases, pre-releases included.
pub const DEFAULT_MANIFEST_URL: &str = "https://api.github.com/repos/jigonzalez930209/ferret/releases?per_page=20";

#[derive(Deserialize)]
struct GithubRelease {
    tag_name: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    assets: Vec<GithubAsset>,
}

#[derive(Deserialize)]
struct GithubAsset {
    name: String,
    browser_download_url: String,
}

/// Fetch the manifest for this build. A GitHub releases API URL resolves to `latest.json`
/// of the newest eligible release; any other URL is read as a manifest directly. With a
/// `key`, only a manifest signed with it is accepted.
pub fn fetch_manifest_for(url: &str, current_version: &str, key: Option<&[u8]>) -> Result<UpdateManifest, String> {
    validate_url(url)?;
    if !is_github_releases_api(url) {
        return fetch_manifest(url, key);
    }
    let text = match fetch_text(url, 4 * 1024 * 1024) {
        Ok(text) => text,
        Err(error) => {
            log::warn!("update: GitHub API failed ({error}); trying the release feed");
            return fetch_manifest_from_feed(url, current_version, key).map_err(|feed_error| {
                trf!(
                    "{error}; release feed: {feed_error}",
                    error = error,
                    feed_error = feed_error
                )
            });
        }
    };
    let releases: Vec<GithubRelease> = serde_json::from_str(&text)
        .map_err(|error| trf!("Invalid GitHub releases response: {error}", error = error))?;
    let manifest_url = pick_release_manifest(&releases, current_version)
        .ok_or_else(|| tr("No published release has an update manifest.").to_owned())?;
    validate_url(&manifest_url)?;
    fetch_manifest(&manifest_url, key)
}

/// Reads a manifest, and its signature once releases are signed.
fn fetch_manifest(url: &str, key: Option<&[u8]>) -> Result<UpdateManifest, String> {
    let text = fetch_text(url, 1024 * 1024)?;
    if let Some(key) = key {
        let signature = fetch_text(&format!("{url}.sig"), 4096)?;
        super::safety::verify_signature(&text, &signature, key)?;
    }
    parse_manifest(&text)
}

/// Resolve the manifest through `github.com/<owner>/<repo>/releases.atom`.
fn fetch_manifest_from_feed(
    api_url: &str,
    current_version: &str,
    key: Option<&[u8]>,
) -> Result<UpdateManifest, String> {
    let repository = api_url
        .split('?')
        .next()
        .and_then(|path| path.strip_prefix("https://api.github.com/repos/"))
        .and_then(|path| path.strip_suffix("/releases"))
        .ok_or_else(|| tr("Not a GitHub releases URL.").to_owned())?;
    let feed = fetch_text(
        &format!("https://github.com/{repository}/releases.atom"),
        4 * 1024 * 1024,
    )?;
    let tags = feed_tags(&feed, current_version);
    let mut last_error = tr("The release feed lists no release.").to_owned();
    for tag in tags.iter().take(3) {
        let url = format!("https://github.com/{repository}/releases/download/{tag}/latest.json");
        match fetch_manifest(&url, key) {
            Ok(manifest) => return Ok(manifest),
            Err(error) => last_error = error,
        }
    }
    Err(last_error)
}

fn feed_tags(feed: &str, current_version: &str) -> Vec<String> {
    let stable_only = parse_version(current_version).1.is_empty();
    let mut tags: Vec<String> = feed
        .split("/releases/tag/")
        .skip(1)
        .filter_map(|rest| rest.split(['"', '<', '\'', ' ']).next())
        .filter(|tag| !tag.is_empty())
        .filter(|tag| !(stable_only && tag.contains('-')))
        .map(ToOwned::to_owned)
        .collect();
    tags.dedup();
    tags.sort_by(|left, right| {
        let left = left.trim_start_matches('v');
        let right = right.trim_start_matches('v');
        if version_is_newer(left, right) {
            Ordering::Less
        } else if version_is_newer(right, left) {
            Ordering::Greater
        } else {
            Ordering::Equal
        }
    });
    tags
}

fn is_github_releases_api(url: &str) -> bool {
    url.split('?')
        .next()
        .is_some_and(|path| path.starts_with("https://api.github.com/repos/") && path.ends_with("/releases"))
}

fn pick_release_manifest(releases: &[GithubRelease], current_version: &str) -> Option<String> {
    let stable_only = parse_version(current_version).1.is_empty();
    releases
        .iter()
        .filter(|release| !release.draft && !(stable_only && release.prerelease))
        .filter(|release| release.assets.iter().any(|asset| asset.name == "latest.json"))
        .max_by(|left, right| {
            let left = left.tag_name.trim_start_matches('v');
            let right = right.tag_name.trim_start_matches('v');
            if version_is_newer(left, right) {
                Ordering::Greater
            } else if version_is_newer(right, left) {
                Ordering::Less
            } else {
                Ordering::Equal
            }
        })
        .and_then(|release| release.assets.iter().find(|asset| asset.name == "latest.json"))
        .map(|asset| asset.browser_download_url.clone())
}

pub(super) fn fetch_text(url: &str, limit: u64) -> Result<String, String> {
    validate_url(url)?;
    let agent = ureq::config::Config::builder()
        .timeout_global(Some(Duration::from_secs(20)))
        .http_status_as_error(false)
        .build()
        .new_agent();
    let response = agent
        .get(url)
        .header("User-Agent", concat!("Ferret/", env!("CARGO_PKG_VERSION")))
        .header("Accept", "application/vnd.github+json")
        .call()
        .map_err(|error| super::friendly_http_error(&error))?;
    let status = response.status().as_u16();
    if !(200..300).contains(&status) {
        return Err(super::friendly_http_status(status));
    }
    let mut body = response;
    body.body_mut()
        .with_config()
        .limit(limit)
        .read_to_string()
        .map_err(|error| super::friendly_http_error(&error))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn release(tag: &str, prerelease: bool, with_manifest: bool) -> GithubRelease {
        GithubRelease {
            tag_name: tag.to_owned(),
            draft: false,
            prerelease,
            assets: if with_manifest {
                vec![GithubAsset {
                    name: "latest.json".to_owned(),
                    browser_download_url: format!("https://example.test/{tag}/latest.json"),
                }]
            } else {
                Vec::new()
            },
        }
    }

    #[test]
    fn github_releases_pick_the_newest_manifest_for_the_channel() {
        let releases = vec![
            release("v1.1.0-rc.1", true, true),
            release("v1.0.0", false, true),
            release("v1.0.0-rc.13", true, true),
            release("v1.2.0", false, false),
        ];
        assert_eq!(
            pick_release_manifest(&releases, "1.0.0-rc.13").as_deref(),
            Some("https://example.test/v1.1.0-rc.1/latest.json")
        );
        assert_eq!(
            pick_release_manifest(&releases, "1.0.0").as_deref(),
            Some("https://example.test/v1.0.0/latest.json")
        );
        assert!(is_github_releases_api(DEFAULT_MANIFEST_URL));
        assert!(!is_github_releases_api("https://example.test/latest.json"));
    }

    #[test]
    fn the_release_feed_lists_tags_newest_first_for_the_channel() {
        let feed = r#"<feed><link rel="alternate" href="https://github.com/o/r/releases"/>
<entry><link rel="alternate" type="text/html" href="https://github.com/o/r/releases/tag/v1.0.0-rc.13"/></entry>
<entry><link rel="alternate" type="text/html" href="https://github.com/o/r/releases/tag/v1.0.0"/></entry>
<entry><link rel="alternate" type="text/html" href="https://github.com/o/r/releases/tag/v1.0.0-rc.14"/></entry>
</feed>"#;
        assert_eq!(
            feed_tags(feed, "1.0.0-rc.13"),
            ["v1.0.0", "v1.0.0-rc.14", "v1.0.0-rc.13"]
        );
        assert_eq!(feed_tags(feed, "1.0.0"), ["v1.0.0"]);
    }
}
