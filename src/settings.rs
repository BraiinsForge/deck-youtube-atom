//! What a user may change on any of these widgets.

/// The rotation and the counts shown, reread on every frame so a change only redraws.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(not(test), expect(dead_code, reason = "used from Task 7"))]
pub(crate) struct Settings {
    pub shown: usize,
    pub period: i64,
    pub show_views: bool,
    pub show_likes: bool,
}

impl Settings {
    #[expect(dead_code, reason = "used from Task 7")]
    pub(crate) fn current() -> Self {
        let params = bmc_wasm_sdk::params::current();
        Self::from_lookup(|key| params.get_i32(key), |key| params.get_bool(key))
    }

    #[cfg_attr(not(test), expect(dead_code, reason = "used from Task 7"))]
    pub(crate) fn from_lookup(
        i32s: impl Fn(&str) -> Option<i32>,
        bools: impl Fn(&str) -> Option<bool>,
    ) -> Self {
        Self {
            shown: usize::try_from(i32s("videos_shown").unwrap_or(3).clamp(1, 5))
                .expect("BUG: clamped to 1..=5"),
            period: i64::from(i32s("seconds_per_video").unwrap_or(15).clamp(5, 300)),
            show_views: bools("show_views").unwrap_or(false),
            show_likes: bools("show_likes").unwrap_or(false),
        }
    }
}

#[cfg(test)]
mod tests {
    use bmc_wasm_sdk::wasm_test;

    use super::Settings;

    #[wasm_test]
    fn counts_beyond_the_manifest_range_are_clamped() {
        let high = Settings::from_lookup(|_| Some(99), |_| None);
        assert_eq!((high.shown, high.period), (5, 99), "99 s is within 5..=300");
        let low = Settings::from_lookup(|_| Some(0), |_| None);
        assert_eq!((low.shown, low.period), (1, 5));
        let highest = Settings::from_lookup(|_| Some(1000), |_| None);
        assert_eq!(highest.period, 300);
    }

    #[wasm_test]
    fn missing_params_take_0_2_17_s_defaults() {
        let settings = Settings::from_lookup(|_| None, |_| None);
        assert_eq!(
            settings,
            Settings {
                shown: 3,
                period: 15,
                show_views: false,
                show_likes: false,
            }
        );
    }
}
