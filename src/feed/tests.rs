use std::borrow::Cow;

use bmc_wasm_sdk::{Verdict, cache, wasm_test};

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

const NOW: i64 = 1_800_000_000;

fn query(content: Content) -> Query {
    Query::of(&config(
        Some(Source::Channel(FIXTURE_CHANNEL.into())),
        content,
    ))
    .expect("a source")
}

/// A state with nothing on flash, as on a first start.
fn fresh(query: Query) -> FeedState {
    cache::evict(&query.key("feed"));
    cache::evict(&query.key("history"));
    FeedState::restore(query)
}

fn empty_feed() -> String {
    let first = XML.find("<entry>").expect("BUG: the fixture has entries");
    let last = XML.rfind("</entry>").expect("BUG: the fixture has entries") + "</entry>".len();
    format!("{}{}", &XML[..first], &XML[last..])
}

#[wasm_test]
fn a_good_reply_is_shown_and_saved_for_the_next_start() {
    let mut state = fresh(query(Content::All));
    assert_eq!(
        state.reply(Answer::Ok, XML.as_bytes(), NOW),
        (Verdict::Accept, ListChange::Changed)
    );
    assert_eq!(state.last, LastCheck::Succeeded);
    let next = FeedState::restore(query(Content::All));
    assert_eq!(
        next.shown.map(|d| d.uploads.len()),
        Some(2),
        "the next start shows it before the first fetch"
    );
    assert!(
        next.restored.is_some(),
        "the card can say how old the restored list is"
    );
}

#[wasm_test]
fn the_same_list_again_is_no_change() {
    let mut state = fresh(query(Content::All));
    state.reply(Answer::Ok, XML.as_bytes(), NOW);
    assert_eq!(
        state.reply(Answer::Ok, XML.as_bytes(), NOW + 300).1,
        ListChange::Same
    );
}

#[wasm_test]
fn an_empty_result_keeps_a_match_that_scrolled_out() {
    let mut state = fresh(query(Content::All));
    state.reply(Answer::Ok, XML.as_bytes(), NOW);
    assert_eq!(
        state.reply(Answer::Ok, empty_feed().as_bytes(), NOW + 300),
        (Verdict::Accept, ListChange::Same)
    );
    assert_eq!(state.shown.as_ref().map(|d| d.uploads.len()), Some(2));
}

#[wasm_test]
fn a_feed_saved_under_another_title_filter_is_never_restored() {
    let mut state = fresh(query(Content::All));
    state.reply(Answer::Ok, XML.as_bytes(), NOW);
    let mut other = config(Some(Source::Channel(FIXTURE_CHANNEL.into())), Content::All);
    other.title_excludes = Some(Cow::Borrowed("something else"));
    let other = Query::of(&other).expect("a source");
    assert_eq!(
        other.key("feed"),
        query(Content::All).key("feed"),
        "the same entry, another identity"
    );
    assert!(FeedState::restore(other).shown.is_none());
}

#[wasm_test]
fn the_derived_playlist_falls_back_to_the_channel_feed_on_its_own_fault_only() {
    for answer in [Answer::Ok, Answer::ClientError] {
        let mut state = fresh(query(Content::Videos));
        assert!(state.url().contains("playlist_id=UULF"));
        assert_eq!(
            state.reply(answer, b"not a feed", NOW),
            (Verdict::RetryAfter(1_000), ListChange::Same)
        );
        assert!(
            state.url().contains("channel_id="),
            "{answer:?} is the playlist's fault"
        );
        assert_eq!(
            state.last,
            LastCheck::NotYet,
            "a fallback is not a failed check"
        );
    }
    let mut state = fresh(query(Content::Videos));
    assert_eq!(
        state.reply(Answer::Failed, b"", NOW).0,
        Verdict::RetryAfter(5_000)
    );
    assert!(
        state.url().contains("playlist_id=UULF"),
        "a network failure would hit the channel feed too"
    );
    assert_eq!(state.last, LastCheck::Failed);
}

#[wasm_test]
fn all_uploads_never_fall_back() {
    let mut state = fresh(query(Content::All));
    assert_eq!(
        state.reply(Answer::ClientError, b"", NOW).0,
        Verdict::RetryAfter(5_000)
    );
    assert_eq!(state.last, LastCheck::Failed);
}

#[wasm_test]
fn startup_failures_retry_after_5_s_three_times_then_every_minute() {
    let mut state = fresh(query(Content::All));
    let retries: Vec<_> = (0..4)
        .map(|_| state.reply(Answer::Failed, b"", NOW).0)
        .collect();
    assert_eq!(
        retries,
        [
            Verdict::RetryAfter(5_000),
            Verdict::RetryAfter(5_000),
            Verdict::RetryAfter(5_000),
            Verdict::RetryAfter(60_000)
        ]
    );
    state.reply(Answer::Ok, XML.as_bytes(), NOW);
    assert_eq!(
        state.reply(Answer::Failed, b"", NOW).0,
        Verdict::RetryAfter(60_000),
        "only before a first success"
    );
}

#[wasm_test]
fn a_failure_keeps_the_list_and_the_next_good_reply_clears_it() {
    let mut state = fresh(query(Content::All));
    state.reply(Answer::Ok, XML.as_bytes(), NOW);
    state.reply(Answer::Failed, b"", NOW + 300);
    assert_eq!(
        (state.last, state.checked),
        (LastCheck::Failed, Some(NOW)),
        "the card says data from NOW"
    );
    assert!(state.shown.is_some());
    state.reply(Answer::Ok, XML.as_bytes(), NOW + 600);
    assert_eq!(state.last, LastCheck::Succeeded);
}

#[wasm_test]
fn an_unusable_body_keeps_the_list_and_counts_as_a_failed_check() {
    let mut state = fresh(query(Content::All));
    state.reply(Answer::Ok, XML.as_bytes(), NOW);
    let unfinished = &XML.as_bytes()[..XML
        .rfind("</feed>")
        .expect("BUG: the fixture closes its root")];
    assert_eq!(
        state.reply(Answer::Ok, unfinished, NOW + 300),
        (Verdict::RetryAfter(60_000), ListChange::Same)
    );
    assert_eq!(state.last, LastCheck::Failed);
    assert_eq!(
        state.shown.as_ref().map(|d| d.uploads.len()),
        Some(2),
        "the last good list stays"
    );
}

#[wasm_test]
fn a_network_change_retries_only_a_failed_or_unchecked_feed() {
    let mut state = fresh(query(Content::All));
    assert!(state.needs_retry(), "no check has run yet");
    state.reply(Answer::Ok, XML.as_bytes(), NOW);
    assert!(!state.needs_retry());
    state.reply(Answer::Failed, b"", NOW);
    assert!(state.needs_retry());
}
