pub(crate) mod atom;

use std::time::Duration;

use bmc_wasm_sdk::{
    FetchOutcome, FetchResponse, FetchSpec, HostClock, Notify, Part, Poll, PollConfig, SystemTime,
    Verdict, cache,
};

use crate::model::{Document, History, UploadKind};
use crate::{ChannelConfig, Source};

pub(crate) const CHECK_INTERVAL_MS: u32 = 5 * 60_000;

/// Which uploads a widget shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Content {
    #[default]
    All,
    Videos,
    Shorts,
}

impl Content {
    pub(crate) fn parse(value: &str) -> Self {
        match value {
            "videos" => Self::Videos,
            "shorts" => Self::Shorts,
            _ => Self::All,
        }
    }

    pub(crate) fn key(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Videos => "videos",
            Self::Shorts => "shorts",
        }
    }

    /// A channel's hidden playlists of its videos (`UULF…`) and Shorts (`UUSH…`) each list 15 of one kind,
    /// so a run of Shorts never pushes the latest video out as it does in the channel feed.
    /// YouTube does not document them, hence [`Endpoint::ChannelFeed`] to fall back on.
    fn feed_url(self, channel: &str, endpoint: Endpoint) -> String {
        let playlist = match (self, endpoint) {
            (Self::Videos, Endpoint::DerivedPlaylist) => Some("UULF"),
            (Self::Shorts, Endpoint::DerivedPlaylist) => Some("UUSH"),
            (Self::All, _) | (_, Endpoint::ChannelFeed) => None,
        };
        match playlist.zip(channel.strip_prefix("UC")) {
            Some((prefix, id)) => {
                format!("https://www.youtube.com/feeds/videos.xml?playlist_id={prefix}{id}")
            }
            None => format!("https://www.youtube.com/feeds/videos.xml?channel_id={channel}"),
        }
    }

    pub(crate) fn apply(self, doc: &mut Document) {
        doc.uploads.retain(|upload| match self {
            Self::All => true,
            Self::Videos => upload.kind == UploadKind::Video,
            Self::Shorts => upload.kind == UploadKind::Short,
        });
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Endpoint {
    #[default]
    DerivedPlaylist,
    ChannelFeed,
}

/// Text a title must and must not contain, lower-cased; a blank setting is `None`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct TitleFilter {
    contains: Option<String>,
    excludes: Option<String>,
}

impl TitleFilter {
    pub(crate) fn new(contains: &str, excludes: &str) -> Self {
        let text = |value: &str| {
            let value = value.trim();
            (!value.is_empty()).then(|| value.to_lowercase())
        };
        Self {
            contains: text(contains),
            excludes: text(excludes),
        }
    }

    pub(crate) fn apply(&self, doc: &mut Document) {
        doc.uploads.retain(|upload| {
            let title = upload.title.to_lowercase();
            self.contains
                .as_ref()
                .is_none_or(|text| title.contains(text.as_str()))
                && self
                    .excludes
                    .as_ref()
                    .is_none_or(|text| !title.contains(text.as_str()))
        });
    }

    /// Names the filter beside a saved feed; the length prefix keeps the two texts apart.
    pub(crate) fn identity(&self) -> String {
        let contains = self.contains.as_deref().unwrap_or_default();
        let excludes = self.excludes.as_deref().unwrap_or_default();
        format!("{}:{contains}{excludes}", contains.len())
    }
}

/// The feed holds only the latest uploads,
/// so a fresh one without a match never hides a match that scrolled out of it.
pub(crate) fn replaces(shown: Option<&Document>, fresh: &Document) -> bool {
    !fresh.uploads.is_empty() || shown.is_none_or(|doc| doc.uploads.is_empty())
}

pub(crate) fn channel_id(input: &str) -> Option<String> {
    let input = input.trim();
    let id = input
        .strip_prefix("https://www.youtube.com/channel/")
        .or_else(|| input.strip_prefix("https://youtube.com/channel/"))
        .unwrap_or(input)
        .trim_end_matches('/');
    (id.len() == 24
        && id.starts_with("UC")
        && id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-'))
    .then(|| id.to_owned())
}

/// The ID after `list=` in a playlist's address; the address itself is not accepted.
pub(crate) fn playlist_id(input: &str) -> Option<String> {
    let id = input.trim();
    ((10..=64).contains(&id.len())
        && id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-'))
    .then(|| id.to_owned())
}

fn playlist_url(id: &str) -> String {
    format!("https://www.youtube.com/feeds/videos.xml?playlist_id={id}")
}

/// What a feed is fetched and filtered by; a change to any of it starts a new `Feed`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Query {
    channel: String,
    playlist: Option<String>,
    content: Content,
    pub(crate) titles: TitleFilter,
}

impl Query {
    /// `None` when there is no source or its IDs are not valid: such a widget never checks.
    #[cfg_attr(not(test), expect(dead_code, reason = "used from Task 7"))]
    pub(crate) fn of(config: &ChannelConfig) -> Option<Self> {
        let (channel, playlist) = match config.source.as_ref()? {
            Source::Channel(channel) => (channel_id(channel)?, None),
            Source::Playlist { channel, playlist } => {
                (channel_id(channel)?, Some(playlist_id(playlist)?))
            }
        };
        Some(Self {
            channel,
            playlist,
            content: config.content,
            titles: TitleFilter::new(
                config.title_contains.as_deref().unwrap_or_default(),
                config.title_excludes.as_deref().unwrap_or_default(),
            ),
        })
    }

    pub(crate) fn channel(&self) -> &str {
        &self.channel
    }

    pub(crate) fn content(&self) -> Content {
        self.content
    }

    pub(crate) fn has_playlist(&self) -> bool {
        self.playlist.is_some()
    }

    pub(crate) fn key(&self, kind: &str) -> String {
        let playlist = self
            .playlist
            .as_ref()
            .map(|id| format!(".{id}"))
            .unwrap_or_default();
        match self.content {
            Content::All => format!("youtube.v1.{}{playlist}.{kind}", self.channel),
            other => format!(
                "youtube.v1.{}{playlist}.{}.{kind}",
                self.channel,
                other.key()
            ),
        }
    }

    pub(crate) fn url(&self, endpoint: Endpoint) -> String {
        match &self.playlist {
            Some(playlist) => playlist_url(playlist),
            None => self.content.feed_url(&self.channel, endpoint),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Answer {
    Ok,
    ClientError,
    Failed,
}

impl Answer {
    pub(crate) fn of(response: &FetchResponse) -> Self {
        if response.ok() {
            Self::Ok
        } else if matches!(response.outcome(), Some(FetchOutcome::Http(400..=499))) {
            Self::ClientError
        } else {
            Self::Failed
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ListChange {
    Same,
    Changed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LastCheck {
    NotYet,
    Succeeded,
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Phase {
    Idle,
    Checking,
}

pub(crate) struct FeedState {
    query: Query,
    endpoint: Endpoint,
    pub(crate) shown: Option<Document>,
    history: History,
    /// When the last check succeeded, in Unix seconds.
    pub(crate) checked: Option<i64>,
    /// When the list restored at startup was saved, in Unix seconds.
    #[cfg_attr(not(test), expect(dead_code, reason = "read from Task 7"))]
    pub(crate) restored: Option<i64>,
    pub(crate) last: LastCheck,
    pub(crate) phase: Phase,
    startup_failures: usize,
}

impl FeedState {
    /// The last good list and the history from flash, so the first frame already has uploads.
    pub(crate) fn restore(query: Query) -> Self {
        let mut history = cache::read_bytes(&query.key("history"))
            .and_then(|entry| String::from_utf8(entry.bytes).ok())
            .and_then(|value| History::decode(&value))
            .unwrap_or_default();
        let mut restored = None;
        // A saved feed records the title filter it was saved under.
        let mut shown = cache::read_bytes(&query.key("feed"))
            .filter(|entry| entry.metadata == query.titles.identity().as_bytes())
            .and_then(|entry| {
                let document = atom::parse(&entry.bytes, query.channel())?;
                restored = i64::try_from(entry.saved_at / 1000).ok();
                Some(document)
            });
        if let Some(document) = &mut shown {
            query.content().apply(document);
            query.titles.apply(document);
            // A lost or corrupt history never turns a restored list into alerts.
            if !history.initialized {
                history.observe(&document.uploads);
            }
        }
        Self {
            query,
            endpoint: Endpoint::DerivedPlaylist,
            shown,
            history,
            checked: None,
            restored,
            last: LastCheck::NotYet,
            phase: Phase::Idle,
            startup_failures: 0,
        }
    }

    pub(crate) fn url(&self) -> String {
        self.query.url(self.endpoint)
    }

    pub(crate) fn reply(&mut self, answer: Answer, body: &[u8], now: i64) -> (Verdict, ListChange) {
        self.phase = Phase::Idle;
        let parsed = (answer == Answer::Ok)
            .then(|| atom::parse(body, self.query.channel()))
            .flatten();
        if let Some(mut document) = parsed {
            self.query.content().apply(&mut document);
            self.query.titles.apply(&mut document);
            self.history.observe(&document.uploads);
            // The Deck keeps no kv store; the per-instance cache is on flash and survives restarts.
            cache::put(
                &self.query.key("history"),
                &[],
                self.history.encode().as_bytes(),
            );
            let mut change = ListChange::Same;
            if replaces(self.shown.as_ref(), &document) {
                cache::put(
                    &self.query.key("feed"),
                    self.query.titles.identity().as_bytes(),
                    body,
                );
                if self.shown.as_ref() != Some(&document) {
                    change = ListChange::Changed;
                }
                self.shown = Some(document);
            }
            self.checked = Some(now);
            self.last = LastCheck::Succeeded;
            self.startup_failures = 0;
            (Verdict::Accept, change)
        } else if !self.query.has_playlist()
            && self.query.content() != Content::All
            && self.endpoint == Endpoint::DerivedPlaylist
            && answer != Answer::Failed
        {
            // An unusable body or a 4xx is the playlist's fault;
            // a network failure or 5xx would hit the channel feed too.
            self.endpoint = Endpoint::ChannelFeed;
            self.phase = Phase::Checking;
            (Verdict::RetryAfter(1_000), ListChange::Same)
        } else {
            self.last = LastCheck::Failed;
            self.startup_failures = self.startup_failures.saturating_add(1);
            // Wi-Fi or DNS may not be up for the first visible scene.
            let retry = if self.checked.is_none() && self.startup_failures <= 3 {
                5_000
            } else {
                60_000
            };
            (Verdict::RetryAfter(retry), ListChange::Same)
        }
    }

    pub(crate) fn needs_retry(&self) -> bool {
        self.last == LastCheck::Failed || self.checked.is_none()
    }
}

/// The poll on the feed URL and the list it keeps; tells `Show` after every check.
#[expect(dead_code, reason = "used from Task 7")]
pub(crate) struct Feed {
    state: FeedState,
    poll: Poll,
    news: Notify<ListChange>,
}

#[expect(dead_code, reason = "used from Task 7")]
impl Feed {
    pub(crate) fn new(query: Query, news: Notify<ListChange>) -> Part<Self> {
        Part::new_cyclic(|me| Self {
            state: FeedState::restore(query),
            // `start` enables it on the first frame, so the restored list is drawn before any fetch runs.
            poll: Poll::register(
                me,
                Self::build,
                Self::on_reply,
                PollConfig {
                    interval_ms: Some(CHECK_INTERVAL_MS),
                    retry_ms: 60_000,
                    enabled: false,
                    ..PollConfig::default()
                },
            ),
            news,
        })
    }

    fn build(&mut self, _poll: &Poll) -> Option<FetchSpec> {
        Some(FetchSpec::get(self.state.url()).timeout(Duration::from_secs(20)))
    }

    fn on_reply(&mut self, _poll: &Poll, response: &FetchResponse) -> Verdict {
        let (verdict, change) = self.state.reply(
            Answer::of(response),
            response.body(),
            SystemTime::now().unix_secs,
        );
        self.news.send(change);
        verdict
    }

    pub(crate) fn start(&mut self) {
        self.state.phase = Phase::Checking;
        self.poll.set_enabled(true);
    }

    /// Check at once after a network change, unless the last check succeeded.
    pub(crate) fn retry_now(&mut self) {
        if self.state.needs_retry() {
            self.state.phase = Phase::Checking;
            self.poll.set_enabled(true);
            self.poll.invalidate();
        }
    }

    pub(crate) fn state(&self) -> &FeedState {
        &self.state
    }
}

#[cfg(test)]
mod tests;
