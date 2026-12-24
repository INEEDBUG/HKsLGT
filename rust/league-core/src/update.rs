use serde::Serialize;
use serde_json::Value;
use std::{cmp::Ordering, error::Error, fmt};

const REPOSITORY: &str = "INEEDBUG/HKsLGT";
const PRODUCT: &str = "maxgamestudio-league";
const MAX_SAFE_INTEGER: u64 = 9_007_199_254_740_991;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LeagueUpdate {
    pub version: String,
    pub url: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct LeagueFeedIdentity {
    pub product: &'static str,
    pub channel: &'static str,
    pub url: &'static str,
}

impl LeagueFeedIdentity {
    pub const STABLE: Self = Self {
        product: PRODUCT,
        channel: "stable",
        url: "https://raw.githubusercontent.com/INEEDBUG/HKsLGT/updater/league-latest.json",
    };

    pub const BETA: Self = Self {
        product: PRODUCT,
        channel: "beta",
        url: "https://raw.githubusercontent.com/INEEDBUG/HKsLGT/updater/league-beta.json",
    };
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdateError {
    Version,
    Manifest,
    Channel,
}

impl fmt::Display for UpdateError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Version => "Invalid League version",
            Self::Manifest => "Invalid League update manifest",
            Self::Channel => "Invalid League update channel",
        })
    }
}

impl Error for UpdateError {}

#[derive(PartialEq, Eq)]
struct Version {
    numbers: [u64; 3],
    beta: Option<u64>,
}

impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Version {
    fn cmp(&self, other: &Self) -> Ordering {
        self.numbers
            .cmp(&other.numbers)
            .then_with(|| match (self.beta, other.beta) {
                (Some(left), Some(right)) => left.cmp(&right),
                (Some(_), None) => Ordering::Less,
                (None, Some(_)) => Ordering::Greater,
                (None, None) => Ordering::Equal,
            })
    }
}

impl Version {
    fn channel(&self) -> &'static str {
        if self.beta.is_some() {
            "beta"
        } else {
            "stable"
        }
    }
}

fn parse_component(value: &str) -> Option<u64> {
    if value.is_empty()
        || (value.starts_with('0') && value.len() > 1)
        || !value.bytes().all(|byte| byte.is_ascii_digit())
    {
        return None;
    }
    value
        .parse()
        .ok()
        .filter(|&number| number <= MAX_SAFE_INTEGER)
}

fn parse_version(value: &str) -> Option<Version> {
    let (core, beta) = match value.split_once("-beta.") {
        Some((core, beta)) => (core, Some(parse_component(beta)?)),
        None => (value, None),
    };
    let mut parts = core.split('.');
    let numbers = [
        parse_component(parts.next()?)?,
        parse_component(parts.next()?)?,
        parse_component(parts.next()?)?,
    ];
    if parts.next().is_some() {
        return None;
    }
    Some(Version { numbers, beta })
}

pub fn league_update_feed(current: &str) -> Result<&'static str, UpdateError> {
    Ok(league_feed_identity(current)?.url)
}

pub fn league_feed_identity(current: &str) -> Result<LeagueFeedIdentity, UpdateError> {
    let installed = parse_version(current).ok_or(UpdateError::Version)?;
    Ok(if installed.beta.is_some() {
        LeagueFeedIdentity::BETA
    } else {
        LeagueFeedIdentity::STABLE
    })
}

pub fn league_update(info: &Value, current: &str) -> Result<Option<LeagueUpdate>, UpdateError> {
    evaluate_update(info, current, None)
}

/// Validate against the specific feed that returned the manifest.
pub fn league_update_from_feed(
    info: &Value,
    current: &str,
    feed: LeagueFeedIdentity,
) -> Result<Option<LeagueUpdate>, UpdateError> {
    evaluate_update(info, current, Some(feed.channel))
}

pub fn compare_league_versions(left: &str, right: &str) -> Result<Ordering, UpdateError> {
    let left = parse_version(left).ok_or(UpdateError::Version)?;
    let right = parse_version(right).ok_or(UpdateError::Version)?;
    Ok(left.cmp(&right))
}

fn evaluate_update(
    info: &Value,
    current: &str,
    feed_channel: Option<&str>,
) -> Result<Option<LeagueUpdate>, UpdateError> {
    // The original checks the installed version before inspecting an object or array's fields.
    if !info.is_object() && !info.is_array() {
        return Err(UpdateError::Manifest);
    }
    let installed = parse_version(current).ok_or(UpdateError::Version)?;
    let channel = info["channel"].as_str().ok_or(UpdateError::Manifest)?;
    let version = info["version"].as_str().ok_or(UpdateError::Manifest)?;
    let url = info["url"].as_str().ok_or(UpdateError::Manifest)?;
    let tag = format!("league-v{version}");
    if info["product"].as_str() != Some(PRODUCT)
        || !matches!(channel, "stable" | "beta")
        || info["tag"].as_str() != Some(tag.as_str())
        || url
            != format!(
                "https://github.com/{REPOSITORY}/releases/download/{tag}/MaxGameStudioLeague_{version}_x64-setup.exe"
            )
    {
        return Err(UpdateError::Manifest);
    }
    let remote = parse_version(version).ok_or(UpdateError::Version)?;
    if channel != remote.channel() || feed_channel.is_some_and(|expected| channel != expected) {
        return Err(UpdateError::Channel);
    }
    if installed.beta.is_none() && remote.beta.is_some() {
        return if feed_channel.is_some() {
            Err(UpdateError::Channel)
        } else {
            Ok(None)
        };
    }
    if feed_channel.is_some()
        && !info["sha256"].as_str().is_some_and(|digest| {
            digest.len() == 64 && digest.bytes().all(|byte| byte.is_ascii_hexdigit())
        })
    {
        return Err(UpdateError::Manifest);
    }
    Ok((remote > installed).then(|| LeagueUpdate {
        version: version.to_owned(),
        url: url.to_owned(),
    }))
}
