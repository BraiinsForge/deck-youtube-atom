#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum UploadKind {
    Video,
    Short,
    Unknown,
}

impl UploadKind {
    #[expect(dead_code, reason = "used from Task 7")]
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
