use std::borrow::Cow;

use bmc_wasm_sdk::wasm_test;

use super::*;
use crate::model::Upload;
use crate::{Avatar, ChannelConfig, Source};

const FIXTURE_CHANNEL: &str = "UCexampleFixtureChannel0";
const XML: &str = include_str!("../../tests/fixtures/feed.xml");

fn fixture(xml: &str) -> Document {
    atom::parse(xml.as_bytes(), FIXTURE_CHANNEL).expect("the fixture reads")
}

#[wasm_test]
fn filters_content_without_guessing() {
    assert_eq!(Content::parse("videos").key(), "videos");
    assert_eq!(Content::parse("shorts").key(), "shorts");
    assert_eq!(Content::parse("invalid").key(), "all");
    assert_eq!(UploadKind::Short.label(), "Short");
    let feed = fixture(XML);
    let mut videos = feed.clone();
    Content::Videos.apply(&mut videos);
    assert_eq!(videos.uploads.len(), 1);
    assert_eq!(videos.uploads[0].id, "lmnopqrstuv");
    let mut shorts = feed.clone();
    Content::Shorts.apply(&mut shorts);
    assert_eq!(shorts.uploads.len(), 1);
    assert_eq!(shorts.uploads[0].id, "abcdefghijk");
    let mut unknown = fixture(&XML.replace("rel=\"alternate\"", "rel=\"other\""));
    Content::All.apply(&mut unknown);
    assert_eq!(unknown.uploads.len(), 2);
    Content::Videos.apply(&mut unknown);
    assert!(unknown.uploads.is_empty());
}

fn upload(id: &str, title: &str) -> Upload {
    Upload {
        kind: UploadKind::Video,
        id: id.to_owned(),
        title: title.to_owned(),
        published: 0,
        thumbnail: String::new(),
        views: None,
        likes: None,
    }
}

fn kept(filter: &TitleFilter) -> Vec<String> {
    let mut doc = Document {
        channel: FIXTURE_CHANNEL.to_owned(),
        uploads: vec![
            upload("episode", "ŠÁRKA & PETR: díl 3"),
            upload("other", "Rozhovor s hostem"),
        ],
    };
    filter.apply(&mut doc);
    doc.uploads.into_iter().map(|upload| upload.id).collect()
}

#[wasm_test]
fn title_filter_ignores_letter_case_beyond_ascii() {
    assert_eq!(
        kept(&TitleFilter::new("  Šárka & Petr ", "")),
        ["episode"],
        "an upper-case title still matches the setting"
    );
}

#[wasm_test]
fn title_filter_leaves_out_what_the_other_widget_shows() {
    assert_eq!(
        kept(&TitleFilter::new("", "šárka & petr")),
        ["other"],
        "the complement of a show's widget shows the rest of the channel"
    );
    assert_eq!(
        kept(&TitleFilter::new("   ", " ")),
        ["episode", "other"],
        "blank settings show every title"
    );
}

#[wasm_test]
fn title_filter_identity_tells_the_two_texts_apart() {
    assert_ne!(
        TitleFilter::new("ab", "").identity(),
        TitleFilter::new("a", "b").identity(),
        "a feed saved under one filter must not restore under another"
    );
}

#[wasm_test]
fn a_feed_without_a_match_keeps_the_last_match_shown() {
    let doc = |uploads| Document {
        channel: FIXTURE_CHANNEL.to_owned(),
        uploads,
    };
    let matched = doc(vec![upload("episode", "Šárka & Petr: díl 3")]);
    let empty = doc(vec![]);
    assert!(
        !replaces(Some(&matched), &empty),
        "the episode stays after it leaves the feed"
    );
    assert!(
        replaces(Some(&matched), &matched),
        "a fresh match replaces the shown one"
    );
    assert!(
        replaces(None, &empty),
        "the first check shows that nothing matches"
    );
}

#[wasm_test]
fn videos_and_shorts_read_the_playlist_of_their_kind() {
    let url = |content: Content, endpoint| content.feed_url(FIXTURE_CHANNEL, endpoint);
    let id = &FIXTURE_CHANNEL[2..];
    assert!(
        url(Content::Videos, Endpoint::DerivedPlaylist)
            .ends_with(&format!("?playlist_id=UULF{id}"))
    );
    assert!(
        url(Content::Shorts, Endpoint::DerivedPlaylist)
            .ends_with(&format!("?playlist_id=UUSH{id}"))
    );
    let channel_feed = format!("?channel_id={FIXTURE_CHANNEL}");
    assert!(url(Content::All, Endpoint::DerivedPlaylist).ends_with(&channel_feed));
    assert!(
        url(Content::Videos, Endpoint::ChannelFeed).ends_with(&channel_feed),
        "the fallback reads the channel feed"
    );
}

#[wasm_test]
fn channel_inputs_are_restricted() {
    assert_eq!(
        channel_id(&format!(
            "https://www.youtube.com/channel/{FIXTURE_CHANNEL}/"
        )),
        Some(FIXTURE_CHANNEL.into())
    );
    assert!(channel_id("@example").is_none());
    assert!(channel_id(&format!("{FIXTURE_CHANNEL}?other=1")).is_none());
}

const PLAYLIST: &str = "PLa1b2c3d4e5f6g7h8i9j0k_l-m3n4o5p6";

#[wasm_test]
fn a_playlist_id_reads_that_playlists_feed() {
    let id = playlist_id(&format!(" {PLAYLIST} ")).expect("a plain playlist ID");
    assert!(playlist_url(&id).ends_with(&format!("?playlist_id={PLAYLIST}")));
}

#[wasm_test]
fn a_playlist_setting_never_smuggles_more_into_the_feed_address() {
    assert!(
        playlist_id(&format!("https://www.youtube.com/playlist?list={PLAYLIST}")).is_none(),
        "an address needs a URL parser, so only the bare ID is taken"
    );
    assert!(playlist_id(&format!("{PLAYLIST}&channel_id={FIXTURE_CHANNEL}")).is_none());
    assert!(playlist_id("PL").is_none(), "too short to be a playlist");
    assert!(playlist_id("").is_none());
}

fn config(source: Option<Source>, content: Content) -> ChannelConfig {
    ChannelConfig {
        source,
        name: None,
        avatar: Avatar::None,
        content,
        title_contains: None,
        title_excludes: Some(Cow::Borrowed("Bonus")),
        socials: Cow::Borrowed(&[]),
    }
}

const CHANNEL: &str = "UCexampleWidgetChannel00";

#[wasm_test]
fn cache_keys_are_0_2_17_s_so_an_offline_upgrade_keeps_its_feed() {
    let channel =
        Query::of(&config(Some(Source::Channel(CHANNEL.into())), Content::All)).expect("a source");
    assert_eq!(
        channel.key("feed"),
        format!("youtube.v1.{CHANNEL}.feed"),
        "all uploads name no content"
    );
    let videos = Query::of(&config(
        Some(Source::Playlist {
            channel: CHANNEL.into(),
            playlist: "PLexampleWidgetPlaylist0000000000".into(),
        }),
        Content::Videos,
    ))
    .expect("a source");
    assert_eq!(
        videos.key("history"),
        format!("youtube.v1.{CHANNEL}.PLexampleWidgetPlaylist0000000000.videos.history")
    );
}

#[wasm_test]
fn the_title_filter_rides_in_the_metadata_not_the_key() {
    let query =
        Query::of(&config(Some(Source::Channel(CHANNEL.into())), Content::All)).expect("a source");
    assert!(!query.key("feed").contains("Bonus"));
    assert_eq!(
        query.titles.identity(),
        "0:bonus",
        "0.2.17's identity: length of contains, then both texts"
    );
}

#[wasm_test]
fn no_source_or_an_invalid_id_never_checks() {
    assert!(Query::of(&config(None, Content::All)).is_none());
    assert!(
        Query::of(&config(
            Some(Source::Channel("not an id".into())),
            Content::All
        ))
        .is_none()
    );
}

#[wasm_test]
fn the_url_follows_the_endpoint() {
    let query = Query::of(&config(
        Some(Source::Channel(CHANNEL.into())),
        Content::Videos,
    ))
    .expect("a source");
    assert_eq!(
        query.url(Endpoint::DerivedPlaylist),
        "https://www.youtube.com/feeds/videos.xml?playlist_id=UULFexampleWidgetChannel00"
    );
    assert_eq!(
        query.url(Endpoint::ChannelFeed),
        format!("https://www.youtube.com/feeds/videos.xml?channel_id={CHANNEL}")
    );
}
