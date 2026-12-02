# deck-youtube-atom

A Rust library for Braiins Deck widgets: a card with a YouTube channel's or playlist's latest uploads, read from its
public Atom feed. It builds against the Deck widget SDK of the 26.11 release (bmc-main's `bmcpkgs/stable-26.11`).

`examples/youtube-channel` is a widget for any channel, set in its settings.

## A widget

A fixed widget's whole `lib.rs`: a `const ChannelConfig` and the six hooks, forwarded to `Channel`.

```rust
use std::borrow::Cow;

use bmc_wasm_sdk::{Bitmap, Building, Widget, include_bitmap, widget};
use deck_youtube_atom::{Avatar, Channel, ChannelConfig, Content, Platform, Social, Source};

const AVATAR: Bitmap = include_bitmap!("assets/avatar.png");

const CONFIG: ChannelConfig = ChannelConfig {
    source: Some(Source::Playlist {
        channel: Cow::Borrowed("UC…"),
        playlist: Cow::Borrowed("PL…"),
    }),
    name: Some(Cow::Borrowed("The Show")),
    avatar: Avatar::Bundled(AVATAR),
    content: Content::Videos,
    title_contains: None,
    title_excludes: None,
    socials: Cow::Borrowed(&[Social {
        platform: Platform::Instagram,
        handle: Cow::Borrowed("@the.show"),
    }]),
};

struct TheShow(Channel);

#[widget]
impl Widget for TheShow {
    fn init(_me: &Building<Self>) -> Self {
        Self(Channel::new(CONFIG))
    }

    fn render(&mut self, delta_ms: u32) {
        self.0.render(delta_ms);
    }

    fn on_wake(&mut self) {
        self.0.on_wake();
    }

    fn on_touch(&mut self) {
        self.0.on_touch();
    }

    fn on_system_update(&mut self) {
        self.0.on_system_update();
    }

    fn on_network_update(&mut self) {
        self.0.on_network_update();
    }

    fn on_params_update(&mut self) {
        self.0.on_params_update();
    }
}
```

`ChannelConfig`:

- `source`: `Source::Channel(id)` for the channel's uploads, or `Source::Playlist { channel, playlist }`; `None` never
  checks
- `name`: shown in place of the channel's own name
- `avatar`: `Avatar::Bundled(bitmap)`, `Avatar::Url(address)` on `yt3.ggpht.com` or `yt3.googleusercontent.com`, or
  `Avatar::None`
- `content`: `Content::All`, `Content::Videos` or `Content::Shorts`
- `title_contains`, `title_excludes`: keep only the uploads whose title has, or lacks, this text, ignoring case
- `socials`: handles shown on the card, on Instagram or Twitch

The example builds its configuration with `ChannelConfig::from_params()` and also calls
`reconfigure(ChannelConfig::from_params())` in `on_params_update`.

## Using it

```toml
[dependencies]
deck-youtube-atom = { git = "https://github.com/BraiinsForge/deck-youtube-atom", tag = "v0.1.0" }

[dev-dependencies]
deck-youtube-atom = { git = "https://github.com/BraiinsForge/deck-youtube-atom", tag = "v0.1.0", features = ["fuel-probe"] }
```

The `fuel-probe` feature exposes `fuel::assert_within_budget`, which feeds the costliest realistic feed through the
reply, the restore from the cache, a thumbnail reply and the card, and fails when one of them takes more than
15 000 000 fuel, 60 % of what a Deck callback gets. A widget repository checks its own configuration with it:

```rust
#[cfg(test)]
mod tests {
    use bmc_wasm_sdk::wasm_test;

    #[wasm_test(
        fuel = 200_000_000,
        reason = "building the fixtures is not part of what is measured"
    )]
    #[cfg_attr(
        debug_assertions,
        ignore = "fuel is measured in the shipped release profile; run it with --release"
    )]
    fn the_costliest_feed_fits_each_callback() {
        deck_youtube_atom::fuel::assert_within_budget(&super::CONFIG);
    }
}
```

Fuel belongs to the shipped build, so the test is ignored in debug and runs with `cargo test --release`.

## Building and checking

```sh
nix flake check       # formatting, Clippy, tests (the fuel tests in release), font coverage, the example's NAR and captures
nix build .#nar       # the example widget's package
nix build .#captures  # the example's PNG captures on every supported target
```

Without Nix, `scripts/check.sh` runs formatting, Clippy and the tests, then the fuel tests in release through
`scripts/fuel.sh`. The tests are `#[wasm_test]`s and run under bmc-main's wasm test runner, which `check.sh` takes from
`BMC_WASM_TEST_RUNNER`: build it with `nix build .#wasm-test-runner` (`result/bin/wasm-test`); `nix develop` sets it.

CI runs `nix flake check`, and the tests again with the `bmc-main` input overridden to `master`, so a host change that
costs more fuel shows before a release carries it.

## Releases

A library change ships as a tag `vX.Y.Z`, matching the version in `Cargo.toml`. A widget repository moves to it by
changing the tag in its `Cargo.toml`, updating `Cargo.lock` and the library's `outputHashes` entry, and bumping its
widget version.

## Licence

GPL-3.0-or-later, see `COPYING`.

The logos in `assets/` are not under that licence. They are trademarks of their owners, and the card shows each one
only beside the channel's handle on that network, following the owners' brand guidelines:

- `instagram.svg` is Meta's Instagram glyph, from its
  [brand resources](https://www.meta.com/brand/resources/instagram/instagram-brand/).
- `twitch.svg` is the Twitch Glitch from [Simple Icons](https://simpleicons.org/), whose drawing is under CC0; see
  `assets/SIMPLE-ICONS-LICENSE.md` and the [Twitch brand guidelines](https://brand.twitch.com/).
