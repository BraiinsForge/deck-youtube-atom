//! What the costliest realistic feed costs each callback, for this library's tests and each widget's.
//! Run it with `cargo test --release`: fuel belongs to the shipped build; a debug one costs about three times as much.

// `log_info!` expands to `ufmt` macros that name the crate by its bare path.
use bmc_wasm_sdk::{Verdict, ufmt};

use crate::feed::{Answer, FeedState, ListChange, Query};
use crate::thumbnails::{MAX_IMAGE_BYTES, accept, frame};
use crate::view::{self, Card, Current, Status, Thumbnail};
use crate::{ChannelConfig, Content, model::UploadKind, settings::Settings};

/// 60 % of the 25 M fuel a Deck callback gets, so a slower day still fits.
pub const BUDGET: u64 = 15_000_000;

const FEED_MAX: &str = include_str!("../tests/fixtures/feed-max.xml");
const FIXTURE_CHANNEL: &str = "UCexampleChannel00000000";
const THUMBNAIL: &[u8] = include_bytes!("../tests/fixtures/thumbnail.jpg");

#[link(wasm_import_module = "env")]
unsafe extern "C" {
    fn host_fuel_remaining() -> u64;
}

/// What `run` takes from the host's fuel meter.
fn fuel_of<T>(run: impl FnOnce() -> T) -> (T, u64) {
    // SAFETY: the test host defines the import; it only reads the meter.
    let before = unsafe { host_fuel_remaining() };
    let out = run();
    // SAFETY: as above.
    let after = unsafe { host_fuel_remaining() };
    (out, before - after)
}

/// Panics unless every callback the costliest feed causes stays within `BUDGET` for `config`.
/// Call it from a `#[wasm_test(fuel = 200_000_000, …)]`.
///
/// The fixture's uploads are standard videos, or Shorts for a `Content::Shorts` config.
/// A `title_contains` none of the fixture's titles holds empties the list and fails the probe;
/// measure such a widget with `title_contains: None`.
pub fn assert_within_budget(config: &ChannelConfig) {
    let query = Query::of(config).expect("a widget under test has a source");
    // The reader accepts only the configured channel. The fixture's root names it without `UC`,
    // as YouTube does, so rewriting that form rewrites the entries' full IDs too.
    let fixture = FIXTURE_CHANNEL
        .strip_prefix("UC")
        .expect("BUG: a channel ID starts with UC");
    let configured = query
        .channel()
        .strip_prefix("UC")
        .expect("BUG: Query::of accepts only UC channel IDs");
    let mut body = FEED_MAX.replace(fixture, configured);
    if query.content() == Content::Shorts {
        body = body.replace(
            "https://www.youtube.com/watch?v=",
            "https://www.youtube.com/shorts/",
        );
    }
    bmc_wasm_sdk::cache::evict(&query.key("feed"));
    bmc_wasm_sdk::cache::evict(&query.key("history"));
    let mut state = FeedState::restore(query.clone());
    let (outcome, reply) = fuel_of(|| state.reply(Answer::Ok, body.as_bytes(), 1_800_000_000));
    assert!(
        matches!(outcome, (Verdict::Accept, ListChange::Changed)),
        "the reader takes the fixture as the configured channel's; a refused feed costs next to nothing"
    );
    let (restored, restore) = fuel_of(|| FeedState::restore(query));
    // The largest body the reply accepts: a real JPEG's header, so it reads as one, padded to the limit.
    let mut image = THUMBNAIL.to_vec();
    image.resize(MAX_IMAGE_BYTES, 0);
    let (accepted, thumbnail) = fuel_of(|| accept(frame(UploadKind::Video), &image));
    assert!(
        accepted.is_some(),
        "the largest thumbnail body is accepted, so its whole path is measured"
    );
    let upload = restored
        .shown
        .as_ref()
        .and_then(|d| d.uploads.first())
        .expect("the configured filters keep some of the fixture's uploads");
    let card = Card {
        width: 1280.0,
        height: 480.0,
        now: 1_800_000_000,
        name: "Made-up Channel",
        current: Some(Current {
            upload,
            thumbnail: Thumbnail::Unavailable,
            backdrop: None,
        }),
        dots: None,
        avatar: None,
        socials: &config.socials,
        status: Status::Listed,
        settings: Settings {
            shown: 5,
            period: 15,
            show_views: true,
            show_likes: true,
        },
    };
    let (_, build) = fuel_of(|| view::card(&card));
    for (what, used) in [
        ("reply", reply),
        ("restore", restore),
        ("thumbnail reply", thumbnail),
        ("card", build),
    ] {
        bmc_wasm_sdk::log_info!("fuel: {what} {used} of {BUDGET}");
        assert!(
            used <= BUDGET,
            "{what} took {used} fuel, over the {BUDGET} a callback may use"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::feed::atom::MAX_FEED_BYTES;
    use crate::{Avatar, Content, Platform, Social, Source};
    use bmc_wasm_sdk::wasm_test;
    use std::borrow::Cow;

    #[wasm_test(
        fuel = 200_000_000,
        reason = "building the fixtures is not part of what is measured"
    )]
    #[cfg_attr(
        debug_assertions,
        ignore = "fuel is measured in the shipped release profile; run it with --release"
    )]
    fn the_costliest_feed_fits_each_callback() {
        assert_within_budget(&ChannelConfig {
            source: Some(Source::Channel(Cow::Borrowed("UCexampleProbeChannel000"))),
            name: None,
            avatar: Avatar::None,
            content: Content::Shorts,
            title_contains: None,
            title_excludes: Some(Cow::Borrowed("never in a title")),
            socials: Cow::Borrowed(&[]),
        });
    }

    #[wasm_test(
        fuel = 200_000_000,
        reason = "building the fixtures is not part of what is measured"
    )]
    #[cfg_attr(
        debug_assertions,
        ignore = "fuel is measured in the shipped release profile; run it with --release"
    )]
    fn a_playlist_of_another_channel_fits_each_callback() {
        const SOCIALS: &[Social] = &[
            Social {
                platform: Platform::Instagram,
                handle: Cow::Borrowed("@made.up.channel"),
            },
            Social {
                platform: Platform::Twitch,
                handle: Cow::Borrowed("@madeupchannel"),
            },
        ];
        assert_within_budget(&ChannelConfig {
            source: Some(Source::Playlist {
                channel: Cow::Borrowed("UCexampleOtherChannel000"),
                playlist: Cow::Borrowed("PLexamplePlaylist0000000"),
            }),
            name: Some(Cow::Borrowed("Made-up Channel")),
            avatar: Avatar::None,
            content: Content::Videos,
            title_contains: None,
            title_excludes: Some(Cow::Borrowed("never in a title")),
            socials: Cow::Borrowed(SOCIALS),
        });
    }

    #[wasm_test(
        fuel = 200_000_000,
        reason = "a debug build reading the fixture costs more fuel than a test gets"
    )]
    fn the_fixture_is_the_largest_feed_youtube_sends() {
        assert!(
            FEED_MAX.len() < MAX_FEED_BYTES,
            "the reader refuses a larger body"
        );
        let document = crate::feed::atom::parse(FEED_MAX.as_bytes(), FIXTURE_CHANNEL)
            .expect("the fixture reads");
        assert_eq!(document.uploads.len(), 15);
        assert!(
            document
                .uploads
                .iter()
                .all(|u| u.title.chars().count() == 100)
        );
        let descriptions: Vec<usize> = FEED_MAX
            .split("<media:description>")
            .skip(1)
            .map(|rest| {
                let (text, _) = rest
                    .split_once("</media:description>")
                    .expect("the fixture closes each description");
                quick_xml::escape::unescape(text)
                    .expect("the fixture escapes its descriptions")
                    .chars()
                    .count()
            })
            .collect();
        assert_eq!(descriptions, [5000; 15], "YouTube's longest description");
    }
}
