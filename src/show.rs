//! The card's state: which upload is shown, and the parts that load what it needs.

use std::borrow::Cow;

use bmc_wasm_sdk::{
    HostClock, Notify, Part, PartHandle, SystemTime, render_ui, request_frame, request_frame_after,
    widget_size,
};

use crate::avatar::Picture;
use crate::feed::{Feed, FeedState, LastCheck, ListChange, Phase, Query};
use crate::model::{Rotation, Upload, display_name};
use crate::settings::Settings;
use crate::thumbnails::{self, Thumbnails};
use crate::view::{self, Card, Current, Dots, Status, Thumbnail};
use crate::{ChannelConfig, Social};

const DEFAULT_NAME: &str = "YouTube Channel";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Startup {
    /// The poll waits for the first frame, so the restored list is drawn before any fetch runs.
    AwaitingFirstFrame,
    Running,
}

pub(crate) struct Show {
    me: PartHandle<Self>,
    query: Option<Query>,
    name: Option<Cow<'static, str>>,
    socials: Cow<'static, [Social]>,
    feed: Option<Part<Feed>>,
    thumbnails: Part<Thumbnails>,
    picture: Part<Picture>,
    rotation: Rotation,
    startup: Startup,
}

pub(crate) fn status(state: Option<&FeedState>) -> Status {
    match state {
        None => Status::NoSource,
        Some(state) if state.last == LastCheck::Failed => Status::Failed {
            data_from: state.checked.or(state.restored),
        },
        Some(state) if state.shown.is_some() => Status::Listed,
        Some(_) => Status::Loading,
    }
}

/// The newest upload always takes its turn; the others join once their thumbnail is on flash.
pub(crate) fn rotating<'a>(latest: &[&'a Upload], ready: impl Fn(&str) -> bool) -> Vec<&'a Upload> {
    latest
        .iter()
        .enumerate()
        .filter(|(index, upload)| *index == 0 || ready(&upload.id))
        .map(|(_, upload)| *upload)
        .collect()
}

impl Show {
    pub(crate) fn new(config: ChannelConfig) -> Part<Self> {
        Part::new_cyclic(|me| {
            thumbnails::forget_legacy();
            let query = Query::of(&config);
            Self {
                me: me.handle(),
                feed: query
                    .clone()
                    .map(|query| Feed::new(query, Notify::new(me, Self::on_feed))),
                thumbnails: Thumbnails::new(Notify::new(me, Self::on_ready)),
                picture: Picture::new(config.avatar, Notify::new(me, Self::on_ready)),
                query,
                name: config.name,
                socials: config.socials,
                rotation: Rotation::default(),
                startup: Startup::AwaitingFirstFrame,
            }
        })
    }

    /// Apply a new configuration; the feed restarts only when its source or a filter changed.
    pub(crate) fn reconfigure(&mut self, config: ChannelConfig) {
        let query = Query::of(&config);
        if query != self.query {
            self.feed = query.clone().map(|query| {
                let news =
                    Notify::new(&self.me, Self::on_feed).expect("BUG: Show is live while it runs");
                let mut feed = Feed::new(query, news);
                if self.startup == Startup::Running {
                    feed.with_mut(Feed::start);
                }
                feed
            });
            self.query = query;
        }
        self.name = config.name;
        self.socials = config.socials;
        self.picture.with_mut(|picture| picture.set(config.avatar));
        request_frame();
    }

    /// The newest uploads the user wants shown, copied so no part stays borrowed while the others run.
    fn latest(&self, settings: Settings) -> Vec<Upload> {
        self.feed.as_ref().map_or_else(Vec::new, |feed| {
            feed.with(|feed| {
                let uploads = feed.state().shown.iter().flat_map(|d| d.uploads.iter());
                uploads.take(settings.shown).cloned().collect()
            })
        })
    }

    /// Off screen no frame runs, so the thumbnails hear of new uploads here and load them meanwhile.
    fn on_feed(&mut self, change: ListChange) {
        if change == ListChange::Changed {
            let latest = self.latest(Settings::current());
            let latest: Vec<&Upload> = latest.iter().collect();
            self.thumbnails
                .with_mut(|thumbnails| thumbnails.sync(&latest));
        }
        request_frame();
    }

    fn on_ready(&mut self, (): ()) {
        request_frame();
    }

    pub(crate) fn on_wake(&mut self) {
        self.thumbnails.with_mut(Thumbnails::on_wake);
        request_frame();
    }

    pub(crate) fn on_network_update(&mut self) {
        if let Some(feed) = &mut self.feed {
            feed.with_mut(Feed::retry_now);
        }
        request_frame();
    }

    pub(crate) fn render(&mut self) {
        if self.startup == Startup::AwaitingFirstFrame {
            self.startup = Startup::Running;
            if let Some(feed) = &mut self.feed {
                feed.with_mut(Feed::start);
            }
        }
        let now = SystemTime::now().unix_secs;
        let settings = Settings::current();
        let size = widget_size();
        let latest = self.latest(settings);
        let (status, checking, feed_name) = match &self.feed {
            Some(feed) => feed.with(|feed| {
                let state = feed.state();
                let name = state.shown.as_ref().map(|d| d.channel.clone());
                (status(Some(state)), state.phase == Phase::Checking, name)
            }),
            None => (Status::NoSource, false, None),
        };
        let latest: Vec<&Upload> = latest.iter().collect();
        // A changed `videos_shown` reaches the thumbnails here, as a settings change only redraws.
        self.thumbnails
            .with_mut(|thumbnails| thumbnails.sync(&latest));
        let rotating = self
            .thumbnails
            .with(|thumbnails| rotating(&latest, |id| thumbnails.ready(id)));
        self.rotation
            .follow(rotating.first().map_or("", |u| u.id.as_str()), now);
        let turn = self.rotation.turn(now, settings.period, rotating.len());
        let current = rotating.get(turn).map(|&upload| {
            self.thumbnails.with_mut(|thumbnails| Current {
                upload,
                thumbnail: thumbnails.show(&upload.id).map_or(
                    Thumbnail::Unavailable,
                    |(bitmap, w, h)| Thumbnail::Shown { bitmap, w, h },
                ),
                backdrop: thumbnails.backdrop(&upload.id),
            })
        });
        let name = display_name(
            self.name
                .as_deref()
                .or(feed_name.as_deref())
                .unwrap_or(DEFAULT_NAME),
            DEFAULT_NAME,
        );
        let card = Card {
            width: size.width as f32,
            height: size.height as f32,
            now,
            name: &name,
            current,
            dots: (rotating.len() > 1).then_some(Dots {
                count: rotating.len(),
                turn,
            }),
            avatar: self.picture.with_mut(Picture::get),
            socials: &self.socials,
            status,
            settings,
        };
        let result = render_ui(size.width, size.height, view::card(&card));
        if rotating.len() > 1 && result.clicks.contains_key(view::NEXT) {
            self.rotation.advance(now, settings.period, turn);
            request_frame();
        }
        let idle_ms: u32 = if checking { 1_000 } else { 30_000 };
        let turn_ms = (rotating.len() > 1)
            .then(|| self.rotation.left(now, settings.period))
            .map_or(idle_ms, |left| {
                u32::try_from(left * 1_000).unwrap_or(idle_ms)
            });
        request_frame_after(idle_ms.min(turn_ms));
    }
}

#[cfg(test)]
mod tests {
    use std::borrow::Cow;

    use bmc_wasm_sdk::wasm_test;

    use super::*;
    use crate::feed::Answer;
    use crate::model::{Upload, UploadKind};
    use crate::{Avatar, ChannelConfig, Content, Source};

    fn upload(id: &str) -> Upload {
        Upload {
            kind: UploadKind::Video,
            id: id.into(),
            title: String::new(),
            published: 0,
            thumbnail: String::new(),
            views: None,
            likes: None,
        }
    }

    #[wasm_test]
    fn the_newest_upload_always_rotates_and_the_others_once_their_thumbnail_is_on_flash() {
        let uploads = [
            upload("aaaaaaaaaaa"),
            upload("bbbbbbbbbbb"),
            upload("ccccccccccc"),
        ];
        let latest: Vec<&Upload> = uploads.iter().collect();
        let ids = |ready: &[&str]| {
            rotating(&latest, |id| ready.contains(&id))
                .iter()
                .map(|u| u.id.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(ids(&[]), ["aaaaaaaaaaa"]);
        assert_eq!(ids(&["ccccccccccc"]), ["aaaaaaaaaaa", "ccccccccccc"]);
    }

    #[wasm_test]
    fn the_status_follows_the_feed() {
        assert_eq!(status(None), Status::NoSource);
        let query = Query::of(&ChannelConfig {
            source: Some(Source::Channel("UCexampleFixtureChannel0".into())),
            name: None,
            avatar: Avatar::None,
            content: Content::All,
            title_contains: None,
            title_excludes: None,
            socials: Cow::Borrowed(&[]),
        })
        .expect("a source");
        bmc_wasm_sdk::cache::evict(&query.key("feed"));
        let mut state = FeedState::restore(query.clone());
        assert_eq!(status(Some(&state)), Status::Loading);
        state.reply(Answer::Failed, b"", 100);
        assert_eq!(status(Some(&state)), Status::Failed { data_from: None });
        state.reply(
            Answer::Ok,
            include_bytes!("../tests/fixtures/feed.xml"),
            200,
        );
        assert_eq!(status(Some(&state)), Status::Listed);
        state.reply(Answer::Failed, b"", 300);
        assert_eq!(
            status(Some(&state)),
            Status::Failed {
                data_from: Some(200)
            }
        );
        let mut next = FeedState::restore(query);
        let saved = next.restored.expect("the good reply was saved");
        next.reply(Answer::Failed, b"", 400);
        assert_eq!(
            status(Some(&next)),
            Status::Failed {
                data_from: Some(saved)
            },
            "a restart that fails at once still dates the restored list"
        );
    }
}
