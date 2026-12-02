pub(crate) mod atom;

use crate::model::{Document, UploadKind};
use crate::{ChannelConfig, Source};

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

    #[cfg_attr(not(test), expect(dead_code, reason = "used from Task 4"))]
    pub(crate) fn apply(self, doc: &mut Document) {
        doc.uploads.retain(|upload| match self {
            Self::All => true,
            Self::Videos => upload.kind == UploadKind::Video,
            Self::Shorts => upload.kind == UploadKind::Short,
        });
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(not(test), expect(dead_code, reason = "used from Task 4"))]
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

    #[cfg_attr(not(test), expect(dead_code, reason = "used from Task 4"))]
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
    #[cfg_attr(not(test), expect(dead_code, reason = "used from Task 4"))]
    pub(crate) fn identity(&self) -> String {
        let contains = self.contains.as_deref().unwrap_or_default();
        let excludes = self.excludes.as_deref().unwrap_or_default();
        format!("{}:{contains}{excludes}", contains.len())
    }
}

/// The feed holds only the latest uploads,
/// so a fresh one without a match never hides a match that scrolled out of it.
#[cfg_attr(not(test), expect(dead_code, reason = "used from Task 4"))]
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
#[cfg_attr(not(test), expect(dead_code, reason = "used from Task 4"))]
pub(crate) struct Query {
    channel: String,
    playlist: Option<String>,
    content: Content,
    pub(crate) titles: TitleFilter,
}

#[cfg_attr(not(test), expect(dead_code, reason = "used from Task 4"))]
impl Query {
    /// `None` when there is no source or its IDs are not valid: such a widget never checks.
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

    #[expect(dead_code, reason = "used from Task 4")]
    pub(crate) fn channel(&self) -> &str {
        &self.channel
    }

    #[expect(dead_code, reason = "used from Task 4")]
    pub(crate) fn content(&self) -> Content {
        self.content
    }

    #[expect(dead_code, reason = "used from Task 4")]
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

#[cfg(test)]
mod tests;
