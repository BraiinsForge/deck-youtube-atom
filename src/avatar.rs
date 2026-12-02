//! The channel picture: a bundled bitmap, or one fetched once from its URL and kept on flash.

use std::time::Duration;

use bmc_wasm_sdk::{
    Bitmap, BitmapId, BitmapSlot, Fetch, FetchRequest, FetchResponse, HostClock, Notify, Part,
    PartHandle, SystemTime, cache, ensure_bitmap_registered, register_bitmap,
};

use crate::{Avatar, model::avatar_url};

const SLOT: BitmapSlot = BitmapSlot::new("youtube.avatar");
const SAVED: &str = "youtube.avatar.png";
const MAX_AVATAR_BYTES: usize = 200_000;

enum Choice {
    Bundled(Bitmap),
    /// The validated 72 px address.
    Url(String),
    None,
}

impl Choice {
    fn of(avatar: Avatar) -> Self {
        match avatar {
            Avatar::Bundled(bitmap) => Self::Bundled(bitmap),
            Avatar::Url(address) => avatar_url(&address).map_or(Self::None, Self::Url),
            Avatar::None => Self::None,
        }
    }
}

/// What the host may still hold under `SLOT`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Held {
    /// Nothing, or the current choice's bitmap.
    Current,
    /// An earlier choice's bitmap, evicted at the next render.
    Stale,
}

pub(crate) struct Picture {
    me: PartHandle<Self>,
    choice: Choice,
    held: Held,
    /// The fetched picture, from flash or the network, while the host may still need it decoded.
    image: Option<Vec<u8>>,
    request: Option<Fetch>,
    retry_at: i64,
    ready: Notify<()>,
}

#[cfg_attr(not(test), expect(dead_code, reason = "used from Task 7"))]
impl Picture {
    pub(crate) fn new(avatar: Avatar, ready: Notify<()>) -> Part<Self> {
        Part::new_cyclic(|me| {
            let mut picture = Self {
                me: me.handle(),
                choice: Choice::None,
                held: Held::Current,
                image: None,
                request: None,
                retry_at: 0,
                ready,
            };
            picture.set(avatar);
            picture
        })
    }

    /// Switch to `avatar`; the same URL keeps what is loaded.
    pub(crate) fn set(&mut self, avatar: Avatar) {
        let choice = Choice::of(avatar);
        if let (Choice::Url(old), Choice::Url(new)) = (&self.choice, &choice)
            && old == new
        {
            return;
        }
        // The host traps an eviction outside a render, so `get` makes it.
        self.held = Held::Stale;
        self.request = None;
        self.retry_at = 0;
        self.image = match &choice {
            Choice::Url(url) => cache::read_bytes(SAVED)
                .filter(|entry| entry.metadata == url.as_bytes())
                .map(|entry| entry.bytes),
            Choice::Bundled(_) | Choice::None => None,
        };
        self.choice = choice;
    }

    /// The picture to draw; call it only while rendering.
    pub(crate) fn get(&mut self) -> Option<BitmapId> {
        if self.held == Held::Stale {
            SLOT.evict();
            self.held = Held::Current;
        }
        let url = match &self.choice {
            Choice::Bundled(bitmap) => return ensure_bitmap_registered(bitmap),
            Choice::None => return None,
            Choice::Url(url) => url,
        };
        if let Some(image) = &self.image {
            // A no-op while the bitmap is resident; it decodes again after the host drops it.
            let bitmap = register_bitmap(SLOT.name(), image);
            if bitmap.is_none() {
                self.image = None;
            }
            return bitmap;
        }
        let now = SystemTime::now().unix_secs;
        if self.request.is_none() && now >= self.retry_at {
            self.retry_at = now + 300;
            self.request = FetchRequest::get(url)
                .timeout(Duration::from_secs(15))
                .send_on(&self.me, Self::on_fetched)
                .ok();
        }
        None
    }

    fn on_fetched(&mut self, response: &FetchResponse) {
        self.request = None;
        let body = response.body();
        if response.ok()
            && !body.is_empty()
            && body.len() <= MAX_AVATAR_BYTES
            && let Choice::Url(url) = &self.choice
        {
            cache::put(SAVED, url.as_bytes(), body);
            self.image = Some(body.to_vec());
        }
        self.ready.send(());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bmc_wasm_sdk::wasm_test;

    #[wasm_test]
    fn a_url_is_fetched_at_72_px_and_anything_else_shows_no_picture() {
        assert!(matches!(
            Choice::of(Avatar::Url("https://yt3.ggpht.com/abc=s160-c-k-c0x00ffffff-no-rj".into())),
            Choice::Url(url) if url == "https://yt3.ggpht.com/abc=s72-cc-rp"
        ));
        assert!(matches!(
            Choice::of(Avatar::Url("https://example.com/a.png".into())),
            Choice::None
        ));
        assert!(matches!(Choice::of(Avatar::None), Choice::None));
    }

    const URL: &str = "https://yt3.ggpht.com/abc=s160-c-k-c0x00ffffff-no-rj";

    #[wasm_test]
    fn a_new_picture_leaves_the_old_bitmap_for_the_next_render_to_evict() {
        let mut picture = Picture::new(Avatar::None, Notify::unheard());
        picture.with_mut(|picture| {
            picture.get();
            picture.set(Avatar::Url(URL.into()));
            assert_eq!(
                picture.held,
                Held::Stale,
                "init and params updates run outside a render, where the host traps an eviction"
            );
            picture.get();
            assert_eq!(picture.held, Held::Current, "the render evicted it");
        });
    }

    #[wasm_test]
    fn the_same_address_keeps_the_loaded_bitmap() {
        let mut picture = Picture::new(Avatar::Url(URL.into()), Notify::unheard());
        picture.with_mut(|picture| {
            picture.get();
            picture.set(Avatar::Url(URL.into()));
            assert_eq!(picture.held, Held::Current);
        });
    }
}
