//! Braiins Deck widgets that show a YouTube channel's or playlist's latest uploads, read from its Atom feed.

use std::borrow::Cow;

use bmc_wasm_sdk::{Bitmap, Part, request_frame};

mod avatar;
mod feed;
mod font_coverage;
#[cfg(any(test, feature = "fuel-probe"))]
pub mod fuel;
mod model;
mod settings;
mod show;
mod thumbnails;
mod view;

pub use feed::Content;

use crate::show::Show;

/// Whose uploads a widget shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    /// Every upload of the channel with this `UC…` ID.
    Channel(Cow<'static, str>),
    /// The uploads of one of the channel's playlists.
    Playlist {
        channel: Cow<'static, str>,
        playlist: Cow<'static, str>,
    },
}

/// The picture beside the channel's name on the card.
pub enum Avatar {
    Bundled(Bitmap),
    /// Fetched once from this address and kept on flash.
    Url(Cow<'static, str>),
    None,
}

/// A network whose logo the card draws beside a handle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Platform {
    Instagram,
    Twitch,
}

/// The channel's account elsewhere, shown in the card's socials row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Social {
    pub platform: Platform,
    pub handle: Cow<'static, str>,
}

/// Everything one widget shows; a fixed widget declares it as a `const`.
pub struct ChannelConfig {
    pub source: Option<Source>,
    pub name: Option<Cow<'static, str>>,
    pub avatar: Avatar,
    pub content: Content,
    pub title_contains: Option<Cow<'static, str>>,
    pub title_excludes: Option<Cow<'static, str>>,
    pub socials: Cow<'static, [Social]>,
}

impl Platform {
    fn parse(value: &str) -> Option<Self> {
        match value {
            "instagram" => Some(Self::Instagram),
            "twitch" => Some(Self::Twitch),
            _ => None,
        }
    }
}

impl ChannelConfig {
    /// The example widget's configuration, from its params.
    pub fn from_params() -> Self {
        let params = bmc_wasm_sdk::params::current();
        Self::from_lookup(|key| params.get_str(key))
    }

    fn from_lookup<'a>(get: impl Fn(&str) -> Option<&'a str>) -> Self {
        let text = |key: &str| get(key).map(str::trim).filter(|value| !value.is_empty());
        let owned = |key: &str| text(key).map(|value| Cow::Owned(value.to_owned()));
        let channel = text("channel").and_then(feed::channel_id);
        let source = match text("playlist") {
            None => channel.map(|channel| Source::Channel(channel.into())),
            // A mistyped playlist stops the checks rather than showing the whole channel.
            Some(playlist) => {
                channel
                    .zip(feed::playlist_id(playlist))
                    .map(|(channel, playlist)| Source::Playlist {
                        channel: channel.into(),
                        playlist: playlist.into(),
                    })
            }
        };
        let socials = (1..=2)
            .filter_map(|n| {
                let platform = Platform::parse(text(&format!("social_{n}_platform"))?)?;
                let handle = owned(&format!("social_{n}_handle"))?;
                Some(Social { platform, handle })
            })
            .collect::<Vec<_>>();
        Self {
            source,
            name: owned("channel_name"),
            avatar: owned("avatar_url").map_or(Avatar::None, Avatar::Url),
            content: Content::parse(text("content_filter").unwrap_or("videos")),
            title_contains: owned("title_contains"),
            title_excludes: owned("title_excludes"),
            socials: Cow::Owned(socials),
        }
    }
}

/// A YouTube channel's card; a widget forwards its hooks here.
pub struct Channel(Part<Show>);

impl Channel {
    /// Restores the last good list from flash; the first check waits for the first frame.
    pub fn new(config: ChannelConfig) -> Self {
        Self(Show::new(config))
    }

    /// Takes a new configuration; only a changed source or filter restarts the feed.
    pub fn reconfigure(&mut self, config: ChannelConfig) {
        self.0.with_mut(|show| show.reconfigure(config));
    }

    /// Draws the card; the first call starts the checks.
    pub fn render(&mut self, _delta_ms: u32) {
        self.0.with_mut(Show::render);
    }

    /// Recovers the thumbnail decodes a sleep cut short.
    pub fn on_wake(&mut self) {
        self.0.with_mut(Show::on_wake);
    }

    /// Redraws the card; a touch has no other effect.
    pub fn on_touch(&mut self) {
        request_frame();
    }

    /// Redraws the card with the new system state.
    pub fn on_system_update(&mut self) {
        request_frame();
    }

    /// Checks at once unless the last check succeeded.
    pub fn on_network_update(&mut self) {
        self.0.with_mut(Show::on_network_update);
    }

    /// The user's settings are reread on every frame.
    pub fn on_params_update(&mut self) {
        request_frame();
    }
}

#[cfg(test)]
mod tests {
    use bmc_wasm_sdk::wasm_test;

    use super::*;

    fn lookup<'a>(pairs: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<&'a str> {
        |key| pairs.iter().find(|(k, _)| *k == key).map(|(_, v)| *v)
    }

    #[wasm_test]
    fn a_mistyped_playlist_stops_the_checks_rather_than_showing_the_channel() {
        let config = ChannelConfig::from_lookup(lookup(&[
            ("channel", "UCexampleWidgetChannel00"),
            ("playlist", "oops"),
        ]));
        assert_eq!(config.source, None);
    }

    #[wasm_test]
    fn a_blank_playlist_means_the_channel() {
        let config = ChannelConfig::from_lookup(lookup(&[
            ("channel", "UCexampleWidgetChannel00"),
            ("playlist", "  "),
        ]));
        assert_eq!(
            config.source,
            Some(Source::Channel("UCexampleWidgetChannel00".into()))
        );
    }

    #[wasm_test]
    fn the_content_filter_defaults_to_videos_as_in_0_2_17() {
        let config = ChannelConfig::from_lookup(lookup(&[("channel", "UCexampleWidgetChannel00")]));
        assert_eq!(config.content, Content::Videos);
    }

    #[wasm_test]
    fn socials_skip_a_platform_of_none_and_a_blank_handle() {
        let config = ChannelConfig::from_lookup(lookup(&[
            ("social_1_platform", "none"),
            ("social_1_handle", "@a"),
            ("social_2_platform", "twitch"),
            ("social_2_handle", " @b "),
        ]));
        assert_eq!(
            &*config.socials,
            [Social {
                platform: Platform::Twitch,
                handle: "@b".into()
            }]
        );
    }

    #[wasm_test]
    fn blank_texts_are_none() {
        let config = ChannelConfig::from_lookup(lookup(&[
            ("channel_name", " "),
            ("title_contains", ""),
            ("title_excludes", "  "),
            ("avatar_url", ""),
        ]));
        assert_eq!(
            (config.name, config.title_contains, config.title_excludes),
            (None, None, None)
        );
        assert!(matches!(config.avatar, Avatar::None));
    }
}
