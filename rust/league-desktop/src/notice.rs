use base64::{engine::general_purpose::STANDARD, Engine};
use maxgamestudio_league_core::update::{league_feed_identity, LeagueFeedIdentity};
use reqwest::{
    header::{ACCEPT, ACCEPT_ENCODING, CACHE_CONTROL, ETAG, IF_NONE_MATCH},
    redirect::Policy,
    Client, RequestBuilder, StatusCode,
};
use ring::signature::{UnparsedPublicKey, ECDSA_P256_SHA256_FIXED};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::HashSet,
    fs::{self, File},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::Mutex,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

pub(super) const NAMESPACE: &str = "league-notice-main";

const PUBLIC_KEY: &str = include_str!("../notice.pub");
const BODY_LIMIT: usize = 64 * 1024;
const CACHE_LIMIT: usize = BODY_LIMIT + 1024;
const ETAG_LIMIT: usize = 256;
const MAX_REVISION: u64 = 9_007_199_254_740_991;
const MAX_TIMESTAMP: u64 = 8_640_000_000_000_000;

const INVALID_FEED: &str = "公告格式无效。";
const INVALID_SIGNATURE: &str = "公告签名无法验证。";
const INVALID_CHANNEL: &str = "公告渠道无法验证。";
const INVALID_RESPONSE: &str = "公告服务器返回了无效的响应。";
const TRANSPORT_ERROR: &str = "暂时无法连接公告服务器。";
const ROLLBACK: &str = "公告版本与已验证的内容冲突。";
const STATE_ERROR: &str = "暂时无法读取公告。";

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
enum Channel {
    Stable,
    Beta,
}

impl Channel {
    fn from_version(version: &str) -> Result<Self, &'static str> {
        match league_feed_identity(version) {
            Ok(LeagueFeedIdentity::STABLE) => Ok(Self::Stable),
            Ok(LeagueFeedIdentity::BETA) => Ok(Self::Beta),
            _ => Err(INVALID_CHANNEL),
        }
    }

    fn url(self) -> &'static str {
        match self {
            Self::Stable => {
                "https://raw.githubusercontent.com/INEEDBUG/HKsLGT/announcements/stable.json"
            }
            Self::Beta => {
                "https://raw.githubusercontent.com/INEEDBUG/HKsLGT/announcements/beta.json"
            }
        }
    }

    fn cache_path(self, directory: &Path) -> PathBuf {
        directory.join(match self {
            Self::Stable => "stable.json",
            Self::Beta => "beta.json",
        })
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Notice {
    id: String,
    revision: u64,
    published_at: u64,
    expires_at: u64,
    title: String,
    body: String,
    title_en: String,
    body_en: String,
}

impl Notice {
    fn valid(&self) -> bool {
        fn valid_text(text: &str, max: usize, multiline: bool) -> bool {
            (1..=max).contains(&text.chars().count())
                && text.chars().all(|ch| match ch {
                    '\n' | '\u{2028}' | '\u{2029}' => multiline,
                    _ => !ch.is_control(),
                })
        }

        (1..=64).contains(&self.id.len())
            && self
                .id
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
            && (1..=MAX_REVISION).contains(&self.revision)
            && (1..=MAX_TIMESTAMP).contains(&self.published_at)
            && (self.expires_at == 0
                || (self.expires_at > self.published_at && self.expires_at <= MAX_TIMESTAMP))
            && valid_text(&self.title, 80, false)
            && valid_text(&self.body, 3000, true)
            && ((self.title_en.is_empty() && self.body_en.is_empty())
                || (valid_text(&self.title_en, 80, false) && valid_text(&self.body_en, 3000, true)))
    }
}

// The declaration order of both payload structs is the signing format shared by the publisher.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(deny_unknown_fields)]
struct Payload {
    schema: u32,
    channel: Channel,
    revision: u64,
    notices: Vec<Notice>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Envelope {
    payload: Payload,
    signature: String,
}

impl Envelope {
    fn parse(bytes: &[u8], channel: Channel, key: &str) -> Result<Self, &'static str> {
        if bytes.len() > BODY_LIMIT {
            return Err(INVALID_FEED);
        }
        let shape: Value = serde_json::from_slice(bytes).map_err(|_| INVALID_FEED)?;
        if !envelope_is_object(&shape) {
            return Err(INVALID_FEED);
        }
        // Parse the original input to also reject duplicate keys.
        let envelope: Self = serde_json::from_slice(bytes).map_err(|_| INVALID_FEED)?;
        envelope.verify(channel, key)?;
        Ok(envelope)
    }

    fn verify(&self, channel: Channel, key: &str) -> Result<(), &'static str> {
        let payload = &self.payload;
        if payload.channel != channel {
            return Err(INVALID_CHANNEL);
        }
        let mut ids = HashSet::new();
        if payload.schema != 1
            || !(1..=MAX_REVISION).contains(&payload.revision)
            || payload.notices.len() > 20
            || !payload
                .notices
                .iter()
                .all(|notice| notice.valid() && ids.insert(&notice.id))
        {
            return Err(INVALID_FEED);
        }

        let key = STANDARD.decode(key.trim()).map_err(|_| INVALID_SIGNATURE)?;
        if key.len() != 65 || key[0] != 4 {
            return Err(INVALID_SIGNATURE);
        }
        let signature = STANDARD
            .decode(&self.signature)
            .map_err(|_| INVALID_SIGNATURE)?;
        if signature.len() != 64 {
            return Err(INVALID_SIGNATURE);
        }
        let canonical = serde_json::to_vec(payload).map_err(|_| INVALID_FEED)?;
        UnparsedPublicKey::new(&ECDSA_P256_SHA256_FIXED, key)
            .verify(&canonical, &signature)
            .map_err(|_| INVALID_SIGNATURE)
    }
}

fn envelope_is_object(value: &Value) -> bool {
    // Serde structs otherwise also deserialize from JSON arrays containing the fields in order.
    value.is_object()
        && value["payload"].is_object()
        && value["payload"]["notices"]
            .as_array()
            .is_some_and(|notices| notices.iter().all(Value::is_object))
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CachedFeed {
    envelope: Envelope,
    etag: Option<String>,
    checked_at: u64,
}

impl CachedFeed {
    fn read(path: &Path, channel: Channel, key: &str) -> Option<Self> {
        let bytes = read_limited(path, CACHE_LIMIT).ok()?;
        let shape: Value = serde_json::from_slice(&bytes).ok()?;
        if !shape.is_object() || !envelope_is_object(&shape["envelope"]) {
            return None;
        }
        let mut feed: Self = serde_json::from_slice(&bytes).ok()?;
        if !(1..=MAX_TIMESTAMP).contains(&feed.checked_at)
            || serde_json::to_vec(&feed.envelope).ok()?.len() > BODY_LIMIT
        {
            return None;
        }
        feed.envelope.verify(channel, key).ok()?;
        feed.etag = feed.etag.filter(|value| valid_etag(value));
        Some(feed)
    }

    fn save(&self, path: &Path) -> io::Result<()> {
        let directory = path
            .parent()
            .ok_or_else(|| io::Error::other("Invalid notice cache path"))?;
        fs::create_dir_all(directory)?;
        let mut candidate = tempfile::NamedTempFile::new_in(directory)?;
        serde_json::to_writer(&mut candidate, self)?;
        candidate.flush()?;
        candidate.as_file().sync_all()?;
        candidate.persist(path).map_err(|error| error.error)?;
        Ok(())
    }

    fn updated(
        previous: Option<&Self>,
        response: NoticeResponse,
        checked_at: u64,
    ) -> Result<Self, &'static str> {
        match response {
            NoticeResponse::Unchanged => {
                let mut cached = previous
                    .filter(|cached| cached.etag.is_some())
                    .cloned()
                    .ok_or(INVALID_RESPONSE)?;
                cached.checked_at = checked_at;
                Ok(cached)
            }
            NoticeResponse::Feed(envelope, etag) => {
                let payload = &envelope.payload;
                if let Some(cached) = previous.map(|cached| &cached.envelope.payload) {
                    if payload.revision < cached.revision
                        || (payload.revision == cached.revision && payload != cached)
                    {
                        return Err(ROLLBACK);
                    }
                }
                Ok(Self {
                    envelope,
                    etag,
                    checked_at,
                })
            }
        }
    }
}

fn read_limited(path: &Path, limit: usize) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    File::open(path)?
        .take(limit as u64 + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() > limit {
        return Err(io::Error::other("Notice file exceeds its size limit"));
    }
    Ok(bytes)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct NoticeSnapshot {
    channel: Channel,
    revision: u64,
    notices: Vec<Notice>,
    checked_at: u64,
    cache_saved: bool,
}

struct CurrentFeed {
    feed: CachedFeed,
    saved: bool,
}

pub(super) struct LeagueNotices {
    channel: Result<Channel, &'static str>,
    cache_path: Option<PathBuf>,
    current: Mutex<Option<CurrentFeed>>,
    refresh_lock: tokio::sync::Mutex<()>,
}

impl LeagueNotices {
    pub(super) fn new(version: &str, cache_directory: Option<PathBuf>) -> Self {
        let channel = Channel::from_version(version);
        let cache_path = if cfg!(test) {
            None
        } else {
            channel
                .ok()
                .zip(cache_directory)
                .map(|(channel, directory)| channel.cache_path(&directory))
        };
        let current = cache_path
            .as_deref()
            .zip(channel.ok())
            .and_then(|(path, channel)| CachedFeed::read(path, channel, PUBLIC_KEY))
            .map(|feed| CurrentFeed { feed, saved: true });
        Self {
            channel,
            cache_path,
            current: Mutex::new(current),
            refresh_lock: tokio::sync::Mutex::new(()),
        }
    }

    pub(super) async fn call(
        &self,
        window: &str,
        method: &str,
        args: &[Value],
    ) -> Result<NoticeSnapshot, &'static str> {
        if window != "main" || !args.is_empty() {
            return Err("无效的公告请求。");
        }
        let channel = self.channel?;
        match method {
            "cached" => self.snapshot(channel),
            "refresh" => self.refresh(channel).await,
            _ => Err("未知的公告操作。"),
        }
    }

    fn snapshot(&self, channel: Channel) -> Result<NoticeSnapshot, &'static str> {
        let current = self.current.lock().map_err(|_| STATE_ERROR)?;
        let (revision, notices, checked_at, cache_saved) = match current.as_ref() {
            Some(entry) => (
                entry.feed.envelope.payload.revision,
                entry.feed.envelope.payload.notices.clone(),
                entry.feed.checked_at,
                entry.saved,
            ),
            None => (0, Vec::new(), 0, true),
        };
        Ok(NoticeSnapshot {
            channel,
            revision,
            notices,
            checked_at,
            cache_saved,
        })
    }

    async fn refresh(&self, channel: Channel) -> Result<NoticeSnapshot, &'static str> {
        #[cfg(test)]
        if self.cache_path.is_none() {
            return self.smoke_refresh(channel);
        }

        let _refresh = self.refresh_lock.try_lock().map_err(|_| "正在刷新公告。")?;
        let etag = self
            .current
            .lock()
            .map_err(|_| STATE_ERROR)?
            .as_ref()
            .and_then(|entry| entry.feed.etag.clone());
        let response = fetch(channel, etag.as_deref()).await?;
        self.accept_response(channel, response, checked_at()?)?;
        self.snapshot(channel)
    }

    fn accept_response(
        &self,
        channel: Channel,
        response: NoticeResponse,
        checked_at: u64,
    ) -> Result<(), &'static str> {
        let mut current = self.current.lock().map_err(|_| STATE_ERROR)?;
        let previous = current.as_ref().map(|entry| &entry.feed);
        let feed = CachedFeed::updated(previous, response, checked_at)?;
        if feed.envelope.payload.channel != channel {
            return Err(INVALID_CHANNEL);
        }
        let saved = self
            .cache_path
            .as_deref()
            .is_some_and(|path| feed.save(path).is_ok());
        *current = Some(CurrentFeed { feed, saved });
        Ok(())
    }

    #[cfg(test)]
    fn smoke_refresh(&self, channel: Channel) -> Result<NoticeSnapshot, &'static str> {
        let checked_at = checked_at()?;
        if let Some(directory) = std::env::var_os("HKSLGT_NOTICE_TEST_DIR") {
            let path = channel.cache_path(Path::new(&directory));
            let bytes = read_limited(&path, BODY_LIMIT).map_err(|_| INVALID_FEED)?;
            let envelope = Envelope::parse(&bytes, channel, PUBLIC_KEY)?;
            let feed = CachedFeed {
                envelope,
                etag: None,
                checked_at,
            };
            *self.current.lock().map_err(|_| STATE_ERROR)? =
                Some(CurrentFeed { feed, saved: true });
            return self.snapshot(channel);
        }
        // WebView smoke runs from the regular app profile without accessing its notice cache.
        Ok(NoticeSnapshot {
            channel,
            revision: 1,
            notices: Vec::new(),
            checked_at,
            cache_saved: true,
        })
    }
}

fn checked_at() -> Result<u64, &'static str> {
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| STATE_ERROR)?
        .as_millis();
    if !(1..=MAX_TIMESTAMP as u128).contains(&timestamp) {
        return Err(STATE_ERROR);
    }
    Ok(timestamp as u64)
}

enum NoticeResponse {
    Unchanged,
    Feed(Envelope, Option<String>),
}

fn build_client() -> Result<Client, &'static str> {
    let _ = rustls::crypto::ring::default_provider().install_default();
    Client::builder()
        .tls_backend_rustls()
        .https_only(true)
        .http1_only()
        .no_proxy()
        .referer(false)
        .redirect(Policy::none())
        .retry(reqwest::retry::never())
        .connect_timeout(Duration::from_secs(5))
        .timeout(Duration::from_secs(10))
        .build()
        .map_err(|_| TRANSPORT_ERROR)
}

fn notice_request(client: &Client, channel: Channel, etag: Option<&str>) -> RequestBuilder {
    let request = client
        .get(channel.url())
        .header(ACCEPT, "application/json")
        .header(ACCEPT_ENCODING, "identity")
        .header(CACHE_CONTROL, "no-cache");
    match etag.filter(|value| valid_etag(value)) {
        Some(etag) => request.header(IF_NONE_MATCH, etag),
        None => request,
    }
}

fn valid_etag(value: &str) -> bool {
    let value = value.strip_prefix("W/").unwrap_or(value);
    value.len() <= ETAG_LIMIT
        && value
            .strip_prefix('"')
            .and_then(|etag| etag.strip_suffix('"'))
            .is_some_and(|etag| etag.bytes().all(|byte| matches!(byte, 0x21 | 0x23..=0x7e)))
}

async fn fetch(channel: Channel, etag: Option<&str>) -> Result<NoticeResponse, &'static str> {
    let client = build_client()?;
    let mut response = notice_request(&client, channel, etag)
        .send()
        .await
        .map_err(|_| TRANSPORT_ERROR)?;
    match response.status() {
        StatusCode::NOT_MODIFIED => return Ok(NoticeResponse::Unchanged),
        StatusCode::OK => {}
        _ => return Err(INVALID_RESPONSE),
    }
    let length = response.content_length().unwrap_or_default();
    if length > BODY_LIMIT as u64 {
        return Err(INVALID_RESPONSE);
    }
    let etag = response
        .headers()
        .get(ETAG)
        .and_then(|value| value.to_str().ok())
        .filter(|value| valid_etag(value))
        .map(str::to_owned);
    let mut bytes = Vec::with_capacity(length as usize);
    while let Some(chunk) = response.chunk().await.map_err(|_| TRANSPORT_ERROR)? {
        if chunk.len() > BODY_LIMIT - bytes.len() {
            return Err(INVALID_RESPONSE);
        }
        bytes.extend_from_slice(&chunk);
    }
    let envelope = Envelope::parse(&bytes, channel, PUBLIC_KEY)?;
    Ok(NoticeResponse::Feed(envelope, etag))
}

#[cfg(test)]
#[path = "notice_tests.rs"]
mod tests;
