//! The library's example: any channel, configured in the widget's settings.

use bmc_wasm_sdk::{Building, Widget, widget};
use deck_youtube_atom::{Channel, ChannelConfig};

struct YoutubeChannel(Channel);

#[widget]
impl Widget for YoutubeChannel {
    fn init(_me: &Building<Self>) -> Self {
        Self(Channel::new(ChannelConfig::from_params()))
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
        self.0.reconfigure(ChannelConfig::from_params());
        self.0.on_params_update();
    }
}
