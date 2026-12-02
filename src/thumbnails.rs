//! The thumbnails of the uploads in rotation, each decoded once and kept on flash under its video.

use std::time::Duration;

use bmc_wasm_sdk::{
    BitmapId, DecodeOutcome, Fetch, FetchRequest, FetchResponse, Fit, HostClock, ImageJobId,
    Notify, Part, PartHandle, SystemTime, cache, decode_image_meta, evict_prefix, image_dimensions,
    register_bitmap_from_cache, set_bitmap_fit_on,
};

use crate::model::{Upload, UploadKind, cut, fit_native, thumbnail_url};

// Decoded this small, the screen-sized draw comes out soft, which stands in for a blur the SDK lacks.
const BACKDROP_SIZE: (u32, u32) = (32, 12);
/// The one-slot tags of earlier versions, left on flash by them.
const LEGACY_TAGS: [&str; 2] = ["youtube.thumbnail", "youtube.backdrop"];
pub(crate) const MAX_IMAGE_BYTES: usize = 1_000_000;

// Video IDs hold no dot, so no tag is a prefix of another's.
fn thumbnail_tag(id: &str) -> String {
    format!("youtube.{id}.thumbnail")
}

fn backdrop_tag(id: &str) -> String {
    format!("youtube.{id}.backdrop")
}

pub(crate) fn frame(kind: UploadKind) -> Option<f32> {
    match kind {
        UploadKind::Video => Some(16.0 / 9.0),
        UploadKind::Short => Some(9.0 / 16.0),
        UploadKind::Unknown => None,
    }
}

/// Drops what earlier versions left on flash.
#[expect(dead_code, reason = "used from Task 7")]
pub(crate) fn forget_legacy() {
    for tag in LEGACY_TAGS {
        cache::evict(tag);
    }
}

fn discard(tag: &str) {
    evict_prefix(tag);
    cache::evict(tag);
}

/// The size of the tag's cached decode, if it was made from `url`.
fn cached(tag: &str, url: &str) -> Option<(u32, u32)> {
    let stat = cache::stat(tag)?;
    let (w, h, identity) = decode_image_meta(&stat.metadata)?;
    (identity == url.as_bytes()).then_some((w, h))
}

/// The size a thumbnail decodes to and the fit the host is asked for.
pub(crate) struct DecodePlan {
    pub(crate) size: (f32, f32),
    pub(crate) fit: Fit,
}

/// How to decode `body`, or `None` when it is empty, too large or not an image.
/// The size is bounded, not just the aspect, so render never enlarges a small source.
pub(crate) fn decode_plan(frame: Option<f32>, body: &[u8]) -> Option<DecodePlan> {
    if body.is_empty() || body.len() > MAX_IMAGE_BYTES {
        return None;
    }
    let (w, h) = image_dimensions(body)?;
    if w == 0 || h == 0 {
        return None;
    }
    let (w, h) = (w as f32, h as f32);
    let size = frame.map_or_else(
        || fit_native(640.0, 360.0, w, h),
        |aspect| cut(w, h, aspect),
    );
    let fit = match frame {
        Some(_) => Fit::Cover {
            w: size.0 as u32,
            h: size.1 as u32,
        },
        None => Fit::Within { w: 640, h: 360 },
    };
    Some(DecodePlan { size, fit })
}

/// What a thumbnail reply keeps: how to decode it, and the body for the backdrop's decode after it.
pub(crate) struct Accepted {
    pub(crate) plan: DecodePlan,
    pub(crate) backdrop_source: Vec<u8>,
}

/// The guest's own work on a thumbnail reply; the decode it then asks for runs in the host.
pub(crate) fn accept(frame: Option<f32>, body: &[u8]) -> Option<Accepted> {
    decode_plan(frame, body).map(|plan| Accepted {
        plan,
        backdrop_source: body.to_vec(),
    })
}

/// Whether a decode that ended while the widget slept left its picture on flash:
/// the entry changed since `before`, noted when the decode was asked for, and it names `url`.
fn decoded_while_asleep(stat: Option<&cache::Stat>, url: &str, before: Option<u64>) -> bool {
    stat.is_some_and(|stat| {
        Some(stat.saved_at) != before
            && decode_image_meta(&stat.metadata)
                .is_some_and(|(_, _, identity)| identity == url.as_bytes())
    })
}

/// Where one thumbnail stands, as `next_fetch` sees it.
#[derive(Clone, Copy)]
enum Slot {
    /// On flash, or its decodes ended asleep and `on_wake` checks flash.
    Saved,
    /// Its fetch is out, or its decode runs.
    Running,
    /// Its fetch waits in the host for a retry time still ahead.
    Scheduled,
    /// Not loaded; fetch it at `retry_at` or later.
    Waiting { retry_at: i64 },
}

#[derive(Debug, PartialEq, Eq)]
enum NextFetch {
    Busy,
    Now(usize),
    /// Nothing is due: fetch this one when it is, which retries a failure even off screen.
    Later {
        index: usize,
        delay_ms: u32,
    },
    Idle,
}

/// The host decodes one image at a time per instance, so one thumbnail loads at a time, newest first.
fn next_fetch(slots: &[Slot], now: i64) -> NextFetch {
    if slots.iter().any(|slot| matches!(slot, Slot::Running)) {
        return NextFetch::Busy;
    }
    if let Some(index) = slots
        .iter()
        .position(|slot| matches!(slot, Slot::Waiting { retry_at } if *retry_at <= now))
    {
        return NextFetch::Now(index);
    }
    if slots.iter().any(|slot| matches!(slot, Slot::Scheduled)) {
        return NextFetch::Idle;
    }
    slots
        .iter()
        .enumerate()
        .filter_map(|(index, slot)| match slot {
            Slot::Waiting { retry_at } => Some((index, *retry_at)),
            Slot::Saved | Slot::Running | Slot::Scheduled => None,
        })
        .min_by_key(|&(_, retry_at)| retry_at)
        .map_or(NextFetch::Idle, |(index, retry_at)| NextFetch::Later {
            index,
            delay_ms: u32::try_from((retry_at - now).saturating_mul(1000)).unwrap_or(u32::MAX),
        })
}

/// A decode the host is running, with its entry's stamp from before it was asked for.
#[derive(Clone, Copy)]
struct Job {
    id: ImageJobId,
    before: Option<u64>,
}

/// Decodes that ended while the widget slept, each with the stamp its `Job` noted.
#[derive(Default)]
struct Asleep {
    thumbnail: Option<Option<u64>>,
    backdrop: Option<Option<u64>>,
}

/// A fetch the host holds: sent once `at` (unix seconds) has come.
struct Request {
    fetch: Fetch,
    at: i64,
}

#[derive(Default)]
struct Image {
    id: String,
    url: String,
    frame: Option<f32>,
    /// The thumbnail's decoded size, once it and the backdrop are on flash.
    saved: Option<(f32, f32)>,
    /// The size the running decode makes, until the backdrop's decode settles it.
    decoding: Option<(f32, f32)>,
    bitmap: Option<BitmapId>,
    backdrop: Option<BitmapId>,
    request: Option<Request>,
    job: Option<Job>,
    backdrop_job: Option<Job>,
    backdrop_source: Option<Vec<u8>>,
    retry_at: i64,
    asleep: Asleep,
}

impl Image {
    fn restore(id: &str, url: &str, frame: Option<f32>) -> Self {
        let saved = cached(&thumbnail_tag(id), url)
            .filter(|_| cached(&backdrop_tag(id), url).is_some())
            .map(|(w, h)| (w as f32, h as f32));
        Self {
            id: id.to_owned(),
            url: url.to_owned(),
            frame,
            saved,
            ..Self::default()
        }
    }

    fn busy(&self, now: i64) -> bool {
        matches!(self.slot(now), Slot::Running) || self.backdrop_source.is_some()
    }

    fn slot(&self, now: i64) -> Slot {
        match &self.request {
            _ if self.saved.is_some() || self.asleep.backdrop.is_some() => Slot::Saved,
            Some(request) if request.at > now => Slot::Scheduled,
            Some(_) => Slot::Running,
            None if self.job.is_some() || self.backdrop_job.is_some() => Slot::Running,
            None => Slot::Waiting {
                retry_at: self.retry_at,
            },
        }
    }
}

/// The thumbnails of the uploads in rotation; tells `Show` after each reply, decode and wake.
pub(crate) struct Thumbnails {
    me: PartHandle<Self>,
    images: Vec<Image>,
    ready: Notify<()>,
}

#[expect(dead_code, reason = "used from Task 7")]
impl Thumbnails {
    pub(crate) fn new(ready: Notify<()>) -> Part<Self> {
        Part::new_cyclic(|me| Self {
            me: me.handle(),
            images: Vec::new(),
            ready,
        })
    }

    /// Keeps the pictures of `uploads`, drops the rest and starts loading the next missing one.
    pub(crate) fn sync(&mut self, uploads: &[&Upload]) {
        let mut old = std::mem::take(&mut self.images);
        for upload in uploads {
            if !thumbnail_url(&upload.thumbnail) {
                continue;
            }
            match old
                .iter()
                .position(|image| image.id == upload.id && image.url == upload.thumbnail)
            {
                Some(index) => self.images.push(old.swap_remove(index)),
                None => self.images.push(Image::restore(
                    &upload.id,
                    &upload.thumbnail,
                    frame(upload.kind),
                )),
            }
        }
        for image in old {
            discard(&thumbnail_tag(&image.id));
            discard(&backdrop_tag(&image.id));
        }
        self.load_next();
    }

    fn load_next(&mut self) {
        let now = SystemTime::now().unix_secs;
        if self
            .images
            .iter()
            .any(|image| matches!(image.slot(now), Slot::Running))
        {
            return;
        }
        if let Some(image) = self
            .images
            .iter_mut()
            .find(|image| image.backdrop_source.is_some())
        {
            let body = image
                .backdrop_source
                .take()
                .expect("BUG: the find above saw a source");
            let before = cache::stat(&backdrop_tag(&image.id)).map(|stat| stat.saved_at);
            let (w, h) = BACKDROP_SIZE;
            image.backdrop_job = set_bitmap_fit_on(
                &self.me,
                &backdrop_tag(&image.id),
                &body,
                Fit::Cover { w, h },
                image.url.as_bytes(),
                Self::on_backdrop_decoded,
            )
            .ok()
            .map(|id| Job { id, before });
            if image.backdrop_job.is_none() {
                image.backdrop_source = Some(body);
            }
            return;
        }
        let slots: Vec<Slot> = self.images.iter().map(|image| image.slot(now)).collect();
        let (index, delay_ms) = match next_fetch(&slots, now) {
            NextFetch::Busy | NextFetch::Idle => return,
            NextFetch::Now(index) => {
                // A due thumbnail goes first; the dropped retry is scheduled again once it has loaded.
                for image in &mut self.images {
                    if image
                        .request
                        .as_ref()
                        .is_some_and(|request| request.at > now)
                    {
                        image.request = None;
                    }
                }
                (index, 0)
            }
            NextFetch::Later { index, delay_ms } => (index, delay_ms),
        };
        let image = &mut self.images[index];
        let request = FetchRequest::get(&image.url).timeout(Duration::from_secs(15));
        let fetch = if delay_ms == 0 {
            request.send_on(&self.me, Self::on_image)
        } else {
            request.send_after_on(&self.me, delay_ms, Self::on_image)
        };
        image.request = fetch.ok().map(|fetch| Request {
            fetch,
            at: now + i64::from(delay_ms / 1000),
        });
        if image.request.is_none() {
            image.retry_at = now + 300;
        }
    }

    /// Whether the upload's thumbnail is on flash, ready to be shown.
    pub(crate) fn ready(&self, id: &str) -> bool {
        self.images
            .iter()
            .any(|image| image.id == id && image.saved.is_some())
    }

    /// The upload's thumbnail and its size, loading it from flash; call it only while rendering.
    pub(crate) fn show(&mut self, id: &str) -> Option<(BitmapId, f32, f32)> {
        // Only the shown upload's pictures stay loaded; the others wait on flash.
        let now = SystemTime::now().unix_secs;
        for image in self
            .images
            .iter_mut()
            .filter(|image| image.id != id && !image.busy(now))
        {
            if image.bitmap.take().is_some() {
                evict_prefix(&thumbnail_tag(&image.id));
            }
            if image.backdrop.take().is_some() {
                evict_prefix(&backdrop_tag(&image.id));
            }
        }
        let image = self.images.iter_mut().find(|image| image.id == id)?;
        let (w, h) = image.saved?;
        if image.bitmap.is_none() {
            image.bitmap = register_bitmap_from_cache(&thumbnail_tag(id));
        }
        if image.backdrop.is_none() {
            image.backdrop = register_bitmap_from_cache(&backdrop_tag(id));
        }
        image.bitmap.map(|bitmap| (bitmap, w, h))
    }

    /// The shown upload's thumbnail cropped to the screen's shape at a few pixels.
    pub(crate) fn backdrop(&self, id: &str) -> Option<BitmapId> {
        self.images
            .iter()
            .find(|image| image.id == id)
            .and_then(|image| image.backdrop)
    }

    fn on_image(&mut self, response: &FetchResponse) {
        if let Some(image) = self.images.iter_mut().find(|image| {
            image
                .request
                .as_ref()
                .is_some_and(|request| request.fetch.id() == response.request_id)
        }) {
            image.retry_at = SystemTime::now().unix_secs + 300;
            image.request = None;
            let accepted = response
                .ok()
                .then(|| accept(image.frame, response.body()))
                .flatten();
            if let Some(accepted) = accepted {
                let before = cache::stat(&thumbnail_tag(&image.id)).map(|stat| stat.saved_at);
                image.decoding = Some(accepted.plan.size);
                image.job = set_bitmap_fit_on(
                    &self.me,
                    &thumbnail_tag(&image.id),
                    response.body(),
                    accepted.plan.fit,
                    image.url.as_bytes(),
                    Self::on_decoded,
                )
                .ok()
                .map(|id| Job { id, before });
                if image.job.is_some() {
                    image.backdrop_source = Some(accepted.backdrop_source);
                } else {
                    image.decoding = None;
                }
            }
        }
        self.load_next();
        self.ready.send(());
    }

    fn on_decoded(&mut self, job: ImageJobId, outcome: DecodeOutcome) {
        if let Some(image) = self
            .images
            .iter_mut()
            .find(|i| i.job.is_some_and(|j| j.id == job))
        {
            let before = image.job.take().expect("BUG: found by its job").before;
            match outcome {
                DecodeOutcome::Ready(bitmap) => image.bitmap = Some(bitmap),
                DecodeOutcome::WhileDormant => image.asleep.thumbnail = Some(before),
                DecodeOutcome::Failed => {
                    image.decoding = None;
                    image.backdrop_source = None;
                }
            }
        }
        self.load_next();
        self.ready.send(());
    }

    fn on_backdrop_decoded(&mut self, job: ImageJobId, outcome: DecodeOutcome) {
        if let Some(image) = self
            .images
            .iter_mut()
            .find(|i| i.backdrop_job.is_some_and(|j| j.id == job))
        {
            let before = image
                .backdrop_job
                .take()
                .expect("BUG: found by its job")
                .before;
            match outcome {
                DecodeOutcome::Ready(bitmap) => {
                    image.backdrop = Some(bitmap);
                    image.saved = image.decoding.take();
                }
                DecodeOutcome::WhileDormant => image.asleep.backdrop = Some(before),
                DecodeOutcome::Failed => image.decoding = None,
            }
        }
        self.load_next();
        self.ready.send(());
    }

    /// Take what decodes finished on flash while asleep; fetch the rest again.
    pub(crate) fn on_wake(&mut self) {
        for image in &mut self.images {
            let asleep = std::mem::take(&mut image.asleep);
            let on_flash = |tag: &str, before| {
                decoded_while_asleep(cache::stat(tag).as_ref(), &image.url, before)
            };
            let thumbnail = asleep
                .thumbnail
                .is_none_or(|before| on_flash(&thumbnail_tag(&image.id), before));
            let backdrop = asleep
                .backdrop
                .is_none_or(|before| on_flash(&backdrop_tag(&image.id), before));
            if thumbnail && backdrop {
                if asleep.backdrop.is_some() {
                    image.saved = image.decoding.take();
                }
            } else {
                discard(&thumbnail_tag(&image.id));
                discard(&backdrop_tag(&image.id));
                *image = Image::restore(&image.id, &image.url, image.frame);
            }
        }
        self.load_next();
        self.ready.send(());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bmc_wasm_sdk::{encode_image_meta, wasm_test};

    /// 480 × 360, YouTube's 4:3 `hqdefault` shape.
    const JPEG: &[u8] = include_bytes!("../tests/fixtures/thumbnail.jpg");

    #[wasm_test]
    fn a_video_is_cut_to_16_9_at_the_source_s_own_pixels() {
        let plan = decode_plan(frame(UploadKind::Video), JPEG).expect("a JPEG decodes");
        assert_eq!(plan.size, (480.0, 270.0));
        assert!(matches!(plan.fit, Fit::Cover { w: 480, h: 270 }));
    }

    #[wasm_test]
    fn an_unknown_kind_fits_640_360_and_is_never_enlarged() {
        let plan = decode_plan(frame(UploadKind::Unknown), JPEG).expect("a JPEG decodes");
        assert_eq!(plan.size, (480.0, 360.0));
        assert!(matches!(plan.fit, Fit::Within { w: 640, h: 360 }));
    }

    #[wasm_test]
    fn an_empty_oversized_or_unreadable_body_is_refused() {
        assert!(decode_plan(None, &[]).is_none());
        assert!(decode_plan(None, &vec![0; MAX_IMAGE_BYTES + 1]).is_none());
        assert!(decode_plan(None, b"<html>").is_none());
    }

    #[wasm_test]
    fn an_accepted_reply_keeps_the_body_for_the_backdrop() {
        let accepted = accept(frame(UploadKind::Video), JPEG).expect("a JPEG decodes");
        assert_eq!(
            accepted.backdrop_source, JPEG,
            "the backdrop decodes from the same bytes later"
        );
        assert!(
            accept(None, b"<html>").is_none(),
            "nothing is kept of a body that is not an image"
        );
    }

    #[wasm_test]
    fn a_decode_that_ended_asleep_counts_only_when_the_entry_changed_and_names_the_upload() {
        const URL: &str = "https://i.ytimg.com/vi/abcdefghijk/hqdefault.jpg";
        let stat = |saved_at, url: &str| cache::Stat {
            saved_at,
            metadata: encode_image_meta(480, 270, url.as_bytes()),
        };
        assert!(decoded_while_asleep(Some(&stat(2, URL)), URL, Some(1)));
        assert!(
            decoded_while_asleep(Some(&stat(2, URL)), URL, None),
            "nothing was on flash before"
        );
        assert!(
            !decoded_while_asleep(Some(&stat(1, URL)), URL, Some(1)),
            "the old entry, untouched"
        );
        assert!(
            !decoded_while_asleep(Some(&stat(2, "https://other")), URL, Some(1)),
            "another upload's"
        );
        assert!(!decoded_while_asleep(None, URL, None));
    }

    const NOW: i64 = 1_800_000_000;

    #[wasm_test]
    fn a_failed_thumbnail_is_scheduled_for_its_retry_time() {
        // Off screen no frame runs and an unchanged feed reply syncs nothing, so only this fetch retries it.
        assert_eq!(
            next_fetch(
                &[Slot::Waiting {
                    retry_at: NOW + 120
                }],
                NOW
            ),
            NextFetch::Later {
                index: 0,
                delay_ms: 120_000
            }
        );
    }

    #[wasm_test]
    fn a_due_thumbnail_goes_before_a_scheduled_retry() {
        let slots = [Slot::Scheduled, Slot::Waiting { retry_at: NOW }];
        assert_eq!(next_fetch(&slots, NOW), NextFetch::Now(1));
    }

    #[wasm_test]
    fn one_thumbnail_loads_at_a_time() {
        assert_eq!(
            next_fetch(&[Slot::Running, Slot::Waiting { retry_at: NOW }], NOW),
            NextFetch::Busy
        );
    }

    #[wasm_test]
    fn a_retry_is_scheduled_once() {
        let slots = [Slot::Scheduled, Slot::Waiting { retry_at: NOW + 10 }];
        assert_eq!(next_fetch(&slots, NOW), NextFetch::Idle);
    }

    #[wasm_test]
    fn a_picture_whose_decodes_ended_asleep_waits_unfetched_for_the_wake() {
        // Fetch replies and timers still arrive while dormant, so a fetch here would redo the work every retry.
        let image = Image {
            asleep: Asleep {
                thumbnail: Some(None),
                backdrop: Some(None),
            },
            ..Image::default()
        };
        assert!(
            matches!(image.slot(NOW), Slot::Saved),
            "on_wake checks flash"
        );
        assert_eq!(next_fetch(&[image.slot(NOW)], NOW), NextFetch::Idle);
    }
}
