#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum UploadKind {
    Video,
    Short,
    Unknown,
}

impl UploadKind {
    #[cfg_attr(not(test), expect(dead_code, reason = "used from Task 7"))]
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Video => "Video",
            Self::Short => "Short",
            Self::Unknown => "Upload",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Upload {
    pub(crate) kind: UploadKind,
    pub(crate) id: String,
    pub(crate) title: String,
    pub(crate) published: i64,
    pub(crate) thumbnail: String,
    pub(crate) views: Option<u64>,
    pub(crate) likes: Option<u64>,
}

#[derive(Clone, Debug)]
#[cfg_attr(not(test), expect(dead_code, reason = "read from Task 4"))]
pub(crate) struct Document {
    pub(crate) channel: String,
    pub(crate) uploads: Vec<Upload>,
}

pub(crate) fn valid_video_id(id: &str) -> bool {
    id.len() == 11
        && id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-')
}

// Only download images from YouTube's image CDN, not arbitrary feed URLs.
pub(crate) fn thumbnail_url(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else {
        return false;
    };
    let Some((host, path)) = rest.split_once('/') else {
        return false;
    };
    matches!(
        host,
        "i.ytimg.com" | "i1.ytimg.com" | "i2.ytimg.com" | "i3.ytimg.com" | "i4.ytimg.com"
    ) && path.starts_with("vi/")
        && !url.chars().any(char::is_whitespace)
}

/// Keep characters covered by the pinned host's sans/fallback fonts.
/// Formatting-only emoji characters must not survive a removed glyph.
#[cfg_attr(not(test), expect(dead_code, reason = "used from Task 7"))]
pub(crate) fn display_name(value: &str, fallback: &str) -> String {
    let filtered: String = value.chars().filter_map(|c| {
        let cp = c as u32;
        if matches!(cp, 0x200B..=0x200F | 0x202A..=0x202E | 0x2060..=0x206F | 0xFE00..=0xFE0F | 0xFEFF | 0xE0000..=0xE01EF) {
            return None;
        }
        if c.is_whitespace() { return Some(' '); }
        let supported = crate::font_coverage::SUPPORTED.binary_search_by(|&(start, end)| {
            if end < cp { std::cmp::Ordering::Less }
            else if start > cp { std::cmp::Ordering::Greater }
            else { std::cmp::Ordering::Equal }
        }).is_ok();
        Some(if supported && !c.is_control() { c } else { ' ' })
    }).collect();
    let clean = filtered.split_whitespace().collect::<Vec<_>>().join(" ");
    if clean.is_empty() {
        fallback.to_owned()
    } else {
        clean
    }
}

pub(crate) fn contain(width: f32, height: f32, aspect: f32) -> (f32, f32) {
    if !aspect.is_finite() || aspect <= 0.0 {
        return (width, height);
    }
    if width / height > aspect {
        (height * aspect, height)
    } else {
        (width, width / aspect)
    }
}

#[cfg_attr(not(test), expect(dead_code, reason = "used from Task 5"))]
pub(crate) fn fit_native(width: f32, height: f32, source_w: f32, source_h: f32) -> (f32, f32) {
    let (w, h) = contain(
        width.min(source_w),
        height.min(source_h),
        source_w / source_h,
    );
    (w.floor().max(1.0), h.floor().max(1.0))
}

/// Seconds from `time` to `now`, or `None` when the clock has not reached `time`,
/// as after a Deck without network starts its clock in 2000.
/// An hour of slack keeps ages on a clock running a little behind YouTube's.
#[cfg_attr(not(test), expect(dead_code, reason = "used from Task 7"))]
pub(crate) fn elapsed(now: i64, time: i64) -> Option<i64> {
    const SLACK_SECS: i64 = 3600;
    let secs = now.saturating_sub(time);
    (secs >= -SLACK_SECS).then_some(secs.max(0))
}

/// A count as YouTube shortens it, rounded down: 999, 1.2K, 12K, 1.2M.
#[cfg_attr(not(test), expect(dead_code, reason = "used from Task 7"))]
pub(crate) fn count(n: u64, noun: &str) -> String {
    const UNITS: [(u64, &str); 3] = [(1_000_000_000, "B"), (1_000_000, "M"), (1_000, "K")];
    let plural = if n == 1 { "" } else { "s" };
    let number = UNITS.iter().find(|(unit, _)| n >= *unit).map_or_else(
        || n.to_string(),
        |(unit, suffix)| {
            let tenths = n / (unit / 10);
            if tenths < 100 && !tenths.is_multiple_of(10) {
                format!("{}.{}{suffix}", tenths / 10, tenths % 10)
            } else {
                format!("{}{suffix}", tenths / 10)
            }
        },
    );
    format!("{number} {noun}{plural}")
}

/// The centred `aspect` cut of a `w`×`h` source, no larger than the 640 × 360 decode.
#[cfg_attr(not(test), expect(dead_code, reason = "used from Task 5"))]
pub(crate) fn cut(w: f32, h: f32, aspect: f32) -> (f32, f32) {
    let (cut_w, cut_h) = contain(w, h, aspect);
    fit_native(640.0, 360.0, cut_w, cut_h)
}

// Keep the most recent 512 IDs, including delayed/out-of-order publications.
// The floor only advances when old history is evicted, never on each poll.
#[derive(Default, Debug)]
#[cfg_attr(not(test), expect(dead_code, reason = "used from Task 4"))]
pub(crate) struct History {
    pub(crate) initialized: bool,
    pub(crate) floor: i64,
    pub(crate) seen: Vec<(String, i64)>,
    pub(crate) unread: usize,
}

#[cfg_attr(not(test), expect(dead_code, reason = "used from Task 4"))]
impl History {
    pub(crate) fn observe(&mut self, uploads: &[Upload]) -> usize {
        let added = if self.initialized {
            uploads
                .iter()
                .filter(|v| {
                    v.published >= self.floor && !self.seen.iter().any(|(id, _)| id == &v.id)
                })
                .count()
        } else {
            self.floor = uploads.iter().map(|v| v.published).min().unwrap_or(0);
            0
        };
        self.initialized = true;
        self.unread = self.unread.saturating_add(added);
        for upload in uploads {
            if !self.seen.iter().any(|(id, _)| id == &upload.id) {
                self.seen.push((upload.id.clone(), upload.published));
            }
        }
        self.seen.sort_by_key(|(_, time)| *time);
        if self.seen.len() > 512 {
            let remove = self.seen.len() - 512;
            self.floor = self.floor.max(self.seen[remove - 1].1.saturating_add(1));
            self.seen.drain(..remove);
        }
        added
    }

    pub(crate) fn encode(&self) -> String {
        let entries: Vec<String> = self
            .seen
            .iter()
            .map(|(id, time)| format!("{id} {time}"))
            .collect();
        format!(
            "v1\n{}\n{}\n{}\n{}",
            self.initialized,
            self.floor,
            self.unread,
            entries.join("\n")
        )
    }

    pub(crate) fn decode(raw: &str) -> Option<Self> {
        if raw.len() > 20_000 {
            return None;
        }
        let mut lines = raw.lines();
        if lines.next()? != "v1" {
            return None;
        }
        let initialized = lines.next()?.parse().ok()?;
        let floor = lines.next()?.parse().ok()?;
        let unread = lines.next()?.parse().ok()?;
        let mut seen = Vec::new();
        for line in lines {
            let (id, time) = line.split_once(' ')?;
            if !valid_video_id(id) || seen.len() >= 512 {
                return None;
            }
            seen.push((id.to_owned(), time.parse().ok()?));
        }
        Some(Self {
            initialized,
            floor,
            unread,
            seen,
        })
    }
}

/// Which upload is shown: the one whose turn it is, counted in whole turns since `anchor`.
#[derive(Default)]
#[cfg_attr(not(test), expect(dead_code, reason = "used from Task 7"))]
pub(crate) struct Rotation {
    /// The newest upload; a new one restarts the rotation at it.
    lead: String,
    anchor: i64,
}

#[cfg_attr(not(test), expect(dead_code, reason = "used from Task 7"))]
impl Rotation {
    /// Restarts the rotation at the newest upload when a new one arrives.
    pub(crate) fn follow(&mut self, lead: &str, now: i64) {
        if self.lead != lead {
            lead.clone_into(&mut self.lead);
            self.anchor = now;
        }
    }

    pub(crate) fn turn(&self, now: i64, period: i64, count: usize) -> usize {
        usize::try_from((now - self.anchor).max(0) / period).unwrap_or(0) % count.max(1)
    }

    /// Seconds until the next turn starts.
    pub(crate) fn left(&self, now: i64, period: i64) -> i64 {
        period - (now - self.anchor).max(0) % period
    }

    /// Starts the turn after `turn` now, so it gets its full time.
    pub(crate) fn advance(&mut self, now: i64, period: i64, turn: usize) {
        self.anchor = now - (i64::try_from(turn).unwrap_or(0) + 1) * period;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bmc_wasm_sdk::wasm_test;

    #[wasm_test]
    fn display_names_preserve_supported_text_and_remove_missing_glyphs() {
        assert_eq!(
            display_name("🔥 Žluťoučký kůň — příběh! 🚀", "Video"),
            "Žluťoučký kůň — příběh!"
        );
        assert_eq!(
            display_name("A\u{301}", "Video"),
            "A\u{301}",
            "combining accents stay"
        );
        assert_eq!(
            display_name("中文 channel", "x"),
            "中文 channel",
            "26.11 draws GB2312 Chinese"
        );
        assert_eq!(
            display_name("a𓀀b", "x"),
            "a b",
            "a character no face covers goes"
        );
        assert_eq!(display_name("👨‍👩‍👧‍👦 🚀", "Video"), "Video");
        assert_eq!(display_name("A\n🚀  B\u{fe0f}", "Video"), "A B");
        assert_eq!(display_name("\u{10ffff}", "Channel"), "Channel");
    }

    #[wasm_test]
    fn a_clock_behind_the_upload_gives_no_age() {
        const UPLOAD_2026: i64 = 1_795_000_000;
        const CLOCK_RESET_2000: i64 = 946_684_800;
        assert_eq!(
            elapsed(CLOCK_RESET_2000, UPLOAD_2026),
            None,
            "a lost clock must not count down to the upload"
        );
        assert_eq!(
            elapsed(UPLOAD_2026 - 300, UPLOAD_2026),
            Some(0),
            "a slightly slow clock still says just now"
        );
        assert_eq!(elapsed(UPLOAD_2026 + 7200, UPLOAD_2026), Some(7200));
    }

    #[wasm_test]
    fn counts_shorten_like_youtube_and_never_round_up() {
        assert_eq!(count(1, "view"), "1 view");
        assert_eq!(count(999, "view"), "999 views");
        assert_eq!(count(1_000, "like"), "1K likes");
        assert_eq!(
            count(1_299, "view"),
            "1.2K views",
            "1.3K would claim views it lacks"
        );
        assert_eq!(
            count(12_763, "view"),
            "12K views",
            "a decimal only below ten"
        );
        assert_eq!(count(999_999, "view"), "999K views");
        assert_eq!(count(8_700_000_000, "view"), "8.7B views");
    }

    #[wasm_test]
    fn cuts_the_picture_out_of_youtubes_four_by_three_thumbnail() {
        assert_eq!(
            cut(480.0, 360.0, 16.0 / 9.0),
            (480.0, 270.0),
            "a video loses its letterbox bars"
        );
        assert_eq!(
            cut(480.0, 360.0, 9.0 / 16.0),
            (202.0, 360.0),
            "a Short loses the blurred sides"
        );
        assert_eq!(
            cut(1280.0, 720.0, 16.0 / 9.0),
            (640.0, 360.0),
            "never beyond the decode limit"
        );
    }

    #[wasm_test]
    fn thumbnails_never_enlarge_source_pixels() {
        assert_eq!(fit_native(618.0, 456.0, 480.0, 360.0), (480.0, 360.0));
        assert_eq!(fit_native(618.0, 456.0, 640.0, 360.0), (618.0, 347.0));
        assert_eq!(fit_native(136.0, 214.0, 480.0, 360.0), (136.0, 102.0));
        assert_eq!(fit_native(618.0, 456.0, 202.0, 360.0), (202.0, 360.0));
    }

    #[wasm_test]
    fn thumbnails_keep_their_aspect_ratio() {
        assert_eq!(contain(320.0, 180.0, 4.0 / 3.0), (240.0, 180.0));
        assert_eq!(contain(320.0, 180.0, 9.0 / 16.0), (101.25, 180.0));
        assert_eq!(contain(320.0, 180.0, 16.0 / 9.0), (320.0, 180.0));
    }
    fn upload(id: &str, published: i64) -> Upload {
        Upload {
            kind: UploadKind::Video,
            id: id.into(),
            published,
            title: "title".into(),
            thumbnail: String::new(),
            views: None,
            likes: None,
        }
    }

    #[wasm_test]
    fn baseline_restart_edits_and_acknowledgment() {
        let old = upload("abcdefghijk", 100);
        let new = upload("lmnopqrstuv", 200);
        let mut h = History::default();
        assert_eq!(h.observe(std::slice::from_ref(&old)), 0);
        let mut h = History::decode(&h.encode()).expect("an encoded history decodes");
        assert_eq!(h.observe(&[new.clone(), old]), 1);
        assert_eq!(h.observe(std::slice::from_ref(&new)), 0);
        assert_eq!(h.observe(&[upload("12345678901", 50)]), 0);
        assert_eq!(h.unread, 1);
        h.unread = 0;
        assert_eq!(
            History::decode(&h.encode())
                .expect("an encoded history decodes")
                .unread,
            0
        );
    }

    #[wasm_test]
    fn delayed_uploads_are_detected() {
        let mut h = History::default();
        h.observe(&[upload("abcdefghijk", 100)]);
        h.observe(&[upload("lmnopqrstuv", 300)]);
        assert_eq!(h.observe(&[upload("12345678901", 200)]), 1);
    }

    #[wasm_test]
    fn empty_channel_and_equal_publication_times() {
        let mut h = History::default();
        assert_eq!(h.observe(&[]), 0);
        assert_eq!(h.observe(&[upload("abcdefghijk", 100)]), 1);
        assert_eq!(h.observe(&[upload("lmnopqrstuv", 100)]), 1);
        assert!(History::decode("broken").is_none());
    }

    #[wasm_test(
        fuel = 500e6,
        reason = "observes 600 polls against a 512-entry history"
    )]
    fn history_is_bounded_and_evicted_uploads_do_not_realert() {
        let mut h = History::default();
        h.observe(&[]);
        for n in 1..=600 {
            h.observe(&[upload(&format!("{n:011}"), n)]);
        }
        assert_eq!(h.seen.len(), 512);
        assert_eq!(h.observe(&[upload("00000000001", 1)]), 0);
        assert!(History::decode(&h.encode()).is_some());
    }
}

/// Channel pictures live on YouTube's image CDN; the widget fetches from no other host.
const AVATAR_HOSTS: [&str; 2] = [
    "https://yt3.ggpht.com/",
    "https://yt3.googleusercontent.com/",
];
/// Twice the drawn size, so the downscale stays sharp.
pub(crate) const AVATAR_PX: usize = 72;

/// The address to fetch for a channel picture's image address, as copied from YouTube.
#[cfg_attr(not(test), expect(dead_code, reason = "used from Task 6"))]
pub(crate) fn avatar_url(address: &str) -> Option<String> {
    let address = address.trim();
    if !AVATAR_HOSTS.iter().any(|host| address.starts_with(host))
        || address
            .chars()
            .any(|c| c.is_whitespace() || matches!(c, '?' | '#' | '\\' | '@'))
    {
        return None;
    }
    let (dir, file) = address.rsplit_once('/')?;
    // Options after `=` pick the size and crop; `cc` crops to a circle, and `rp` asks for a PNG,
    // since the default JPEG fills the corners white.
    let image = file.split_once('=').map_or(file, |(image, _)| image);
    if image.is_empty() {
        return None;
    }
    Some(format!("{dir}/{image}=s{AVATAR_PX}-cc-rp"))
}

#[cfg(test)]
mod avatar_tests {
    use super::*;
    use bmc_wasm_sdk::wasm_test;

    #[wasm_test]
    fn requests_a_small_round_avatar_whatever_options_were_copied() {
        assert_eq!(
            avatar_url(" https://yt3.googleusercontent.com/uZ3a-Ab_9=s160-c-k-c0x00ffffff-no-rj ")
                .as_deref(),
            Some("https://yt3.googleusercontent.com/uZ3a-Ab_9=s72-cc-rp")
        );
        assert_eq!(
            avatar_url("https://yt3.ggpht.com/ytc/AIdro_x").as_deref(),
            Some("https://yt3.ggpht.com/ytc/AIdro_x=s72-cc-rp"),
            "an address without options still gets the size, the circle crop and PNG"
        );
    }

    #[wasm_test]
    fn fetches_nothing_outside_youtubes_image_cdn() {
        for refused in [
            "",
            "http://yt3.ggpht.com/a=s88",
            "https://yt3.ggpht.com.example.com/a=s88",
            "https://yt3.ggpht.com@example.com/a=s88",
            "https://example.com/yt3.ggpht.com/a=s88",
            "https://yt3.ggpht.com/a=s88?redirect=https://example.com",
            "https://yt3.ggpht.com/=s88",
            "https://yt3.ggpht.com/",
        ] {
            assert!(
                avatar_url(refused).is_none(),
                "{refused} must not be fetched"
            );
        }
    }
}

#[cfg(test)]
mod rotation_tests {
    use super::Rotation;
    use bmc_wasm_sdk::wasm_test;

    const PERIOD: i64 = 15;

    fn started_at(anchor: i64) -> Rotation {
        let mut rotation = Rotation::default();
        rotation.follow("newest", anchor);
        rotation
    }

    #[wasm_test]
    fn a_new_upload_shows_at_once() {
        let mut rotation = started_at(1_000);
        rotation.follow("newer", 1_020);
        assert_eq!(rotation.turn(1_020, PERIOD, 3), 0);
    }

    #[wasm_test]
    fn a_check_with_the_same_newest_upload_keeps_the_turn() {
        let mut rotation = started_at(1_000);
        rotation.follow("newest", 1_020);
        assert_eq!(rotation.turn(1_020, PERIOD, 3), 1);
    }

    #[wasm_test]
    fn the_newest_upload_shows_first_for_a_full_turn() {
        let rotation = started_at(1_000);
        assert_eq!(rotation.turn(1_000, PERIOD, 3), 0);
        assert_eq!(
            rotation.turn(1_014, PERIOD, 3),
            0,
            "a turn lasts the whole period"
        );
        assert_eq!(rotation.turn(1_015, PERIOD, 3), 1);
    }

    #[wasm_test]
    fn the_rotation_wraps_back_to_the_newest() {
        assert_eq!(started_at(1_000).turn(1_045, PERIOD, 3), 0);
    }

    #[wasm_test]
    fn a_tap_shows_the_next_upload_for_a_full_turn() {
        let mut rotation = started_at(1_000);
        rotation.advance(1_010, PERIOD, 0);
        assert_eq!(rotation.turn(1_010, PERIOD, 3), 1);
        assert_eq!(
            rotation.left(1_010, PERIOD),
            PERIOD,
            "the tapped-to upload gets its whole turn"
        );
    }

    #[wasm_test]
    fn a_tap_on_the_last_upload_returns_to_the_newest() {
        let mut rotation = started_at(1_000);
        rotation.advance(1_035, PERIOD, 2);
        assert_eq!(rotation.turn(1_035, PERIOD, 3), 0);
    }

    #[wasm_test]
    fn a_clock_set_back_keeps_the_newest_upload() {
        assert_eq!(started_at(1_000).turn(500, PERIOD, 3), 0);
    }

    #[wasm_test]
    fn the_next_frame_lands_on_the_next_turn() {
        assert_eq!(started_at(1_000).left(1_004, PERIOD), 11);
    }
}
