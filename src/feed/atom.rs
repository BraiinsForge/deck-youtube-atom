use quick_xml::NsReader;
use quick_xml::events::{BytesStart, Event};
use quick_xml::name::{Namespace, ResolveResult};

use crate::model::{Document, Upload, UploadKind, thumbnail_url, valid_video_id};

const ATOM: &[u8] = b"http://www.w3.org/2005/Atom";
const YT: &[u8] = b"http://www.youtube.com/xml/schemas/2015";
const MEDIA: &[u8] = b"http://search.yahoo.com/mrss/";
pub(crate) const MAX_FEED_BYTES: usize = 512_000;
/// YouTube serves 15; on the 26.11 host a release build reads an entry for about 0.68 M fuel,
/// so a 25 M callback affords about 36.
const MAX_ENTRIES: usize = 20;

fn video_kind(url: &str, id: &str) -> UploadKind {
    let Some(path) = url
        .strip_prefix("https://www.youtube.com/")
        .or_else(|| url.strip_prefix("http://www.youtube.com/"))
        .or_else(|| url.strip_prefix("https://youtube.com/"))
    else {
        return UploadKind::Unknown;
    };
    if path.split('?').next() == Some(format!("shorts/{id}").as_str()) {
        UploadKind::Short
    } else if path
        .strip_prefix("watch?")
        .is_some_and(|query| query.split('&').any(|pair| pair == format!("v={id}")))
    {
        UploadKind::Video
    } else {
        UploadKind::Unknown
    }
}

/// The first matching element decides, as a DOM lookup does, even when its value is missing.
#[derive(Default)]
enum First<T> {
    #[default]
    Unseen,
    Seen(Option<T>),
}

impl<T> First<T> {
    fn see(&mut self, value: impl FnOnce() -> Option<T>) {
        if matches!(self, Self::Unseen) {
            *self = Self::Seen(value());
        }
    }

    fn value(self) -> Option<T> {
        match self {
            Self::Seen(value) => value,
            Self::Unseen => None,
        }
    }
}

#[derive(Default, PartialEq, Eq)]
enum Author {
    #[default]
    Unseen,
    Reading,
    Read,
}

#[derive(Default)]
struct Root {
    channel: First<String>,
    title: First<String>,
    author: Author,
    author_name: First<String>,
}

#[derive(Default)]
struct Entry {
    id: First<String>,
    channel: First<String>,
    title: First<String>,
    published: First<String>,
    link: First<String>,
    thumbnail: First<String>,
    views: First<u64>,
    likes: First<u64>,
}

#[derive(Clone, Copy)]
enum TextField {
    RootChannel,
    RootTitle,
    AuthorName,
    Id,
    Channel,
    Title,
    Published,
}

/// An element's text up to its first child element, comment or end tag.
struct Capture {
    field: TextField,
    text: Option<String>,
}

fn text_slot<'a>(
    field: TextField,
    root: &'a mut Root,
    entry: Option<&'a mut Entry>,
) -> &'a mut First<String> {
    match (field, entry) {
        (TextField::RootChannel, _) => &mut root.channel,
        (TextField::RootTitle, _) => &mut root.title,
        (TextField::AuthorName, _) => &mut root.author_name,
        (TextField::Id, Some(entry)) => &mut entry.id,
        (TextField::Channel, Some(entry)) => &mut entry.channel,
        (TextField::Title, Some(entry)) => &mut entry.title,
        (TextField::Published, Some(entry)) => &mut entry.published,
        (_, None) => unreachable!("BUG: an entry's text is captured only inside an entry"),
    }
}

fn attribute(element: &BytesStart, name: &[u8]) -> Option<String> {
    let value = element.try_get_attribute(name).ok()??;
    Some(value.unescape_value().ok()?.into_owned())
}

/// Reads the feed as a stream rather than a DOM:
/// a whole-document tree of a long feed costs more fuel than one callback gets,
/// and nearly all of it is description text the widget never shows.
fn read(
    body: &[u8],
    expected_channel: &str,
    parse_date: impl Fn(&str) -> Option<i64>,
) -> Option<Document> {
    if body.len() > MAX_FEED_BYTES {
        return None;
    }
    let mut reader = NsReader::from_reader(body);
    reader.config_mut().expand_empty_elements = true;
    let mut depth = 0;
    let mut root = Root::default();
    let mut entry: Option<Entry> = None;
    let mut capture: Option<Capture> = None;
    let mut uploads: Vec<Upload> = Vec::new();
    let mut entries = 0;
    loop {
        let (namespace, event) = reader.read_resolved_event().ok()?;
        if let Some(open) = capture.as_mut() {
            match &event {
                Event::Text(text) => {
                    let text = text.unescape().ok()?;
                    open.text.get_or_insert_default().push_str(&text);
                    continue;
                }
                Event::CData(text) => {
                    let text = std::str::from_utf8(text).ok()?;
                    open.text.get_or_insert_default().push_str(text);
                    continue;
                }
                _ => {
                    let done = capture.take().expect("BUG: matched as open above");
                    text_slot(done.field, &mut root, entry.as_mut()).see(|| done.text);
                }
            }
        }
        match event {
            Event::Start(element) => {
                depth += 1;
                let namespace = match namespace {
                    ResolveResult::Bound(Namespace(namespace)) => namespace,
                    ResolveResult::Unbound | ResolveResult::Unknown(_) => b"",
                };
                let mut text = |field| capture = Some(Capture { field, text: None });
                match (
                    depth,
                    namespace,
                    element.local_name().as_ref(),
                    entry.as_mut(),
                ) {
                    (1, ATOM, b"feed", _) => {}
                    (1, ..) => return None,
                    (2, ATOM, b"entry", _) => {
                        if entries == MAX_ENTRIES {
                            break;
                        }
                        entries += 1;
                        entry = Some(Entry::default());
                    }
                    (2, YT, b"channelId", _) => text(TextField::RootChannel),
                    (2, ATOM, b"title", _) => text(TextField::RootTitle),
                    (2, ATOM, b"author", _) if root.author == Author::Unseen => {
                        root.author = Author::Reading;
                    }
                    (3, ATOM, b"name", None) if root.author == Author::Reading => {
                        text(TextField::AuthorName);
                    }
                    (3, YT, b"videoId", Some(_)) => text(TextField::Id),
                    (3, YT, b"channelId", Some(_)) => text(TextField::Channel),
                    (3, ATOM, b"title", Some(_)) => text(TextField::Title),
                    (3, ATOM, b"published", Some(_)) => text(TextField::Published),
                    (3, ATOM, b"link", Some(entry))
                        if attribute(&element, b"rel").as_deref() == Some("alternate") =>
                    {
                        entry.link.see(|| attribute(&element, b"href"));
                    }
                    (3.., MEDIA, b"thumbnail", Some(entry)) => {
                        entry.thumbnail.see(|| attribute(&element, b"url"));
                    }
                    (3.., MEDIA, b"statistics", Some(entry)) => {
                        entry
                            .views
                            .see(|| attribute(&element, b"views")?.parse().ok());
                    }
                    (3.., MEDIA, b"starRating", Some(entry)) => {
                        entry
                            .likes
                            .see(|| attribute(&element, b"count")?.parse().ok());
                    }
                    _ => {}
                }
            }
            Event::End(_) => {
                match depth {
                    1 => break,
                    2 if root.author == Author::Reading => root.author = Author::Read,
                    2 => {
                        if let Some(done) = entry.take() {
                            if matches!(&done.channel, First::Seen(Some(channel)) if channel != expected_channel)
                            {
                                return None;
                            }
                            if let Some(upload) = finish(done, expected_channel, &parse_date)
                                && !uploads.iter().any(|u| u.id == upload.id)
                            {
                                uploads.push(upload);
                            }
                        }
                    }
                    _ => {}
                }
                depth -= 1;
            }
            Event::Eof => return None,
            _ => {}
        }
    }
    // Entries came, yet none was usable: an unusable body, not an empty feed.
    if entries > 0 && uploads.is_empty() {
        return None;
    }
    let root_channel = root.channel.value()?;
    // Some YouTube feeds omit UC on the root ID, but not on entry IDs.
    if root_channel != expected_channel
        && Some(root_channel.as_str()) != expected_channel.strip_prefix("UC")
    {
        return None;
    }
    // A playlist feed's title names the playlist; its author is the channel.
    let channel: String = root
        .author_name
        .value()
        .or(root.title.value())?
        .chars()
        .take(160)
        .collect();
    uploads.sort_by(|a, b| b.published.cmp(&a.published).then_with(|| a.id.cmp(&b.id)));
    Some(Document { channel, uploads })
}

fn finish(
    entry: Entry,
    expected_channel: &str,
    parse_date: impl Fn(&str) -> Option<i64>,
) -> Option<Upload> {
    let id = entry.id.value()?;
    if !valid_video_id(&id) || entry.channel.value()? != expected_channel {
        return None;
    }
    let title = entry.title.value()?.chars().take(300).collect();
    let published = parse_date(&entry.published.value()?)?;
    let kind = entry
        .link
        .value()
        .map_or(UploadKind::Unknown, |url| video_kind(&url, &id));
    let thumbnail = entry
        .thumbnail
        .value()
        .filter(|url| thumbnail_url(url))
        .unwrap_or_else(|| format!("https://i.ytimg.com/vi/{id}/hqdefault.jpg"));
    Some(Upload {
        kind,
        id,
        title,
        published,
        thumbnail,
        views: entry.views.value(),
        likes: entry.likes.value(),
    })
}

#[cfg_attr(not(test), expect(dead_code, reason = "used from Task 4"))]
pub(crate) fn parse(body: &[u8], expected_channel: &str) -> Option<Document> {
    read(body, expected_channel, bmc_wasm_sdk::parse_datetime)
}

#[cfg(test)]
mod tests {
    use super::*;
    use bmc_wasm_sdk::wasm_test;
    const CHANNEL: &str = "UCexampleFixtureChannel0";
    const XML: &str = include_str!("../../tests/fixtures/feed.xml");

    #[wasm_test]
    fn classifies_links_without_guessing() {
        let feed = parse(XML.as_bytes(), CHANNEL).expect("the fixture reads");
        assert_eq!(feed.uploads[0].kind, UploadKind::Short);
        assert_eq!(feed.uploads[1].kind, UploadKind::Video);
        assert_eq!(
            video_kind("https://example.com/shorts/abcdefghijk", "abcdefghijk"),
            UploadKind::Unknown
        );
        assert_eq!(
            video_kind("https://www.youtube.com/shorts/other", "abcdefghijk"),
            UploadKind::Unknown
        );
        let unknown = XML.replace("rel=\"alternate\"", "rel=\"other\"");
        let unknown = parse(unknown.as_bytes(), CHANNEL).expect("an entry without a link reads");
        assert_eq!(unknown.uploads.len(), 2);
        assert!(
            unknown
                .uploads
                .iter()
                .all(|upload| upload.kind == UploadKind::Unknown)
        );
    }

    #[wasm_test]
    fn parses_namespaces_entities_and_thumbnail() {
        let feed = parse(XML.as_bytes(), CHANNEL).expect("the fixture reads");
        assert_eq!(feed.channel, "Example & friends");
        assert_eq!(feed.uploads[0].title, "A new & useful video");
        assert!(feed.uploads[0].thumbnail.ends_with("/hqdefault.jpg"));
        assert!(feed.uploads[0].published > feed.uploads[1].published);
    }

    #[wasm_test]
    fn a_playlist_feed_is_named_after_its_channel() {
        let playlist = XML.replacen(
            "<title>Example &amp; friends</title>",
            "<title>Videos</title><author><name>Example &amp; friends</name></author>",
            1,
        );
        let feed = parse(playlist.as_bytes(), CHANNEL).expect("the playlist feed reads");
        assert_eq!(
            feed.channel, "Example & friends",
            "not the playlist's title"
        );
    }

    #[wasm_test]
    fn another_channels_feed_or_an_error_page_is_refused() {
        assert!(parse(XML.as_bytes(), "UCaaaaaaaaaaaaaaaaaaaaaa").is_none());
        assert!(parse(b"<html>error</html>", CHANNEL).is_none());
    }

    #[wasm_test]
    fn only_the_broken_entry_is_dropped() {
        let uploads = |xml: String| parse(xml.as_bytes(), CHANNEL).map(|d| d.uploads.len());
        assert_eq!(
            uploads(XML.replace("abcdefghijk", "bad")),
            Some(1),
            "an invalid ID"
        );
        assert_eq!(
            uploads(XML.replace("2026-11-25", "invalid")),
            Some(1),
            "an invalid date"
        );
        assert_eq!(
            uploads(XML.replace("</feed>", "<entry/></feed>")),
            Some(2),
            "an entry without its fields"
        );
    }

    #[wasm_test]
    fn an_entry_from_another_channel_refuses_the_whole_feed() {
        // The last occurrence is the second entry's; the root and the first entry keep the right ID.
        let at = XML
            .rfind(CHANNEL)
            .expect("BUG: the fixture names its channel");
        let mixed = format!(
            "{}UCaaaaaaaaaaaaaaaaaaaaaa{}",
            &XML[..at],
            &XML[at + CHANNEL.len()..]
        );
        assert!(
            parse(mixed.as_bytes(), CHANNEL).is_none(),
            "the reply is not this channel's feed"
        );
    }

    #[wasm_test]
    fn a_feed_longer_than_youtube_serves_shows_its_first_uploads() {
        let entry = |n: usize| {
            format!(
                "<entry><yt:videoId>video{n:06}</yt:videoId><yt:channelId>{CHANNEL}</yt:channelId>\
                 <title>Upload {n}</title><published>2026-11-25T12:00:00+00:00</published></entry>"
            )
        };
        let entries: String = (0..MAX_ENTRIES + 30).map(entry).collect();
        let long = XML.replace("</feed>", &format!("{entries}</feed>"));
        let feed = parse(long.as_bytes(), CHANNEL).expect("the entries within the limit");
        assert_eq!(
            feed.uploads.len(),
            MAX_ENTRIES,
            "the fixture's 2 and the first 18 added"
        );
        assert!(feed.uploads.iter().any(|upload| upload.id == "video000017"));
        assert!(feed.uploads.iter().all(|upload| upload.id != "video000018"));
    }

    #[wasm_test]
    fn a_cut_off_download_never_replaces_the_feed() {
        let whole = XML.trim_end();
        assert!(parse(whole.as_bytes(), CHANNEL).is_some());
        for cut in [
            whole.len() - "</feed>".len(),
            whole.find("</entry>").expect("an entry"),
        ] {
            assert!(
                parse(&whole.as_bytes()[..cut], CHANNEL).is_none(),
                "the uploads after byte {cut} would go missing"
            );
        }
    }

    #[wasm_test]
    fn elements_are_told_apart_by_namespace_not_prefix() {
        let renamed = XML
            .replace("xmlns:yt=", "xmlns:youtube=")
            .replace("<yt:", "<youtube:")
            .replace("</yt:", "</youtube:");
        assert!(parse(renamed.as_bytes(), CHANNEL).is_some());
        let foreign = XML.replace(
            "xmlns:yt=\"http://www.youtube.com/xml/schemas/2015\"",
            "xmlns:yt=\"http://example.com/other\"",
        );
        assert!(
            parse(foreign.as_bytes(), CHANNEL).is_none(),
            "another vocabulary's videoId is not YouTube's"
        );
    }

    #[wasm_test]
    fn thumbnail_inputs_are_restricted() {
        assert!(!thumbnail_url("https://i.ytimg.com.evil.test/vi/a.jpg"));
        assert!(!thumbnail_url("http://127.0.0.1/vi/a.jpg"));
    }

    #[wasm_test]
    fn accepts_short_root_id_but_requires_full_entry_ids() {
        let shortened = XML.replacen(
            "<yt:channelId>UCexampleFixtureChannel0</yt:channelId>",
            "<yt:channelId>exampleFixtureChannel0</yt:channelId>",
            1,
        );
        assert!(parse(shortened.as_bytes(), CHANNEL).is_some());
        let broken = shortened.replace("<yt:channelId>UC", "<yt:channelId>");
        assert!(parse(broken.as_bytes(), CHANNEL).is_none());
    }

    /// `xml` with the first `count` `<yt:videoId>`s holding an ID YouTube never issues;
    /// each entry stays well-formed, so only `finish` can drop it.
    fn with_ids_broken(xml: &str, count: usize) -> String {
        const TAG: &str = "<yt:videoId>";
        let mut out = String::new();
        let mut rest = xml;
        for _ in 0..count {
            let Some(at) = rest.find(TAG) else { break };
            let start = at + TAG.len();
            let end = start + rest[start..].find('<').expect("BUG: the element closes");
            out.push_str(&rest[..start]);
            out.push_str("not an id");
            rest = &rest[end..];
        }
        out.push_str(rest);
        out
    }

    #[wasm_test]
    fn a_malformed_entry_is_dropped_and_the_others_stay() {
        let whole = parse(XML.as_bytes(), CHANNEL).expect("the fixture reads");
        let broken = parse(with_ids_broken(XML, 1).as_bytes(), CHANNEL)
            .expect("one bad entry no longer refuses the feed");
        assert_eq!(
            broken.uploads.len(),
            whole.uploads.len() - 1,
            "only the malformed entry goes"
        );
    }

    #[wasm_test]
    fn a_feed_whose_every_entry_is_malformed_is_refused() {
        assert!(
            parse(with_ids_broken(XML, usize::MAX).as_bytes(), CHANNEL).is_none(),
            "an all-dropped feed is unusable, so the derived playlist falls back"
        );
    }

    #[wasm_test]
    fn a_feed_with_no_entries_is_a_valid_empty_feed() {
        let first = XML.find("<entry>").expect("BUG: the fixture has entries");
        let last = XML.rfind("</entry>").expect("BUG: the fixture has entries") + "</entry>".len();
        let empty = format!("{}{}", &XML[..first], &XML[last..]);
        assert_eq!(
            parse(empty.as_bytes(), CHANNEL).map(|d| d.uploads.len()),
            Some(0)
        );
    }

    #[wasm_test]
    fn an_unfinished_document_is_refused_whole() {
        let cut = XML
            .rfind("</feed>")
            .expect("BUG: the fixture closes its root");
        assert!(parse(&XML.as_bytes()[..cut], CHANNEL).is_none());
    }
}
