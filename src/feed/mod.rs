pub(crate) mod atom;

/// Which uploads a widget shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Content {
    #[default]
    All,
    Videos,
    Shorts,
}

impl Content {
    pub(crate) fn parse(value: &str) -> Self {
        match value {
            "videos" => Self::Videos,
            "shorts" => Self::Shorts,
            _ => Self::All,
        }
    }
}

pub(crate) fn channel_id(input: &str) -> Option<String> {
    let input = input.trim();
    let id = input
        .strip_prefix("https://www.youtube.com/channel/")
        .or_else(|| input.strip_prefix("https://youtube.com/channel/"))
        .unwrap_or(input)
        .trim_end_matches('/');
    (id.len() == 24
        && id.starts_with("UC")
        && id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-'))
    .then(|| id.to_owned())
}

/// The ID after `list=` in a playlist's address; the address itself is not accepted.
pub(crate) fn playlist_id(input: &str) -> Option<String> {
    let id = input.trim();
    ((10..=64).contains(&id.len())
        && id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-'))
    .then(|| id.to_owned())
}
