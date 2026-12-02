use super::*;
use crate::model::UploadKind;
use bmc_wasm_sdk::wasm_test;

const NOW: i64 = 1_800_000_000;

fn upload() -> Upload {
    Upload {
        kind: UploadKind::Video,
        id: "abcdefghijk".into(),
        title: "A made-up title".into(),
        published: NOW - 2 * 3600,
        thumbnail: "https://i.ytimg.com/vi/abcdefghijk/hqdefault.jpg".into(),
        views: Some(1_234),
        likes: Some(56),
    }
}

fn settings(show_views: bool, show_likes: bool) -> Settings {
    Settings {
        shown: 3,
        period: 15,
        show_views,
        show_likes,
    }
}

fn card<'a>(status: Status, current: Option<Current<'a>>) -> Card<'a> {
    Card {
        width: 1280.0,
        height: 480.0,
        now: NOW,
        name: "Made-up Channel",
        current,
        dots: None,
        avatar: None,
        socials: &[],
        status,
        settings: settings(false, false),
    }
}

#[wasm_test]
fn with_no_upload_the_title_says_why() {
    let cases = [
        (Status::NoSource, "Add a channel ID in settings."),
        (
            Status::Failed { data_from: None },
            "YouTube unavailable. Retrying…",
        ),
        (Status::Listed, "No matching uploads."),
        (Status::Loading, "Checking this channel…"),
    ];
    for (status, expected) in cases {
        assert_eq!(title(&card(status, None)), expected, "{status:?}");
    }
}

#[wasm_test]
fn an_upload_s_title_wins_over_the_status() {
    let upload = upload();
    let current = Current {
        upload: &upload,
        thumbnail: Thumbnail::Unavailable,
        backdrop: None,
    };
    assert_eq!(
        title(&card(Status::Failed { data_from: None }, Some(current))),
        "A made-up title"
    );
}

#[wasm_test]
fn a_failed_check_says_how_old_the_data_is_on_a_wide_card_only() {
    let failed = card(
        Status::Failed {
            data_from: Some(NOW - 120),
        },
        None,
    );
    assert_eq!(
        failure(&failed, Layout::Wide).as_deref(),
        Some("Last check failed · data from 2m ago")
    );
    assert_eq!(
        failure(&failed, Layout::Compact),
        None,
        "a compact card has no line for it"
    );
    let never = card(Status::Failed { data_from: None }, None);
    assert_eq!(
        failure(&never, Layout::Wide).as_deref(),
        Some("Last check failed · retrying")
    );
    assert_eq!(
        failure(&card(Status::Listed, None), Layout::Wide),
        None,
        "a healthy check leaves the room to the title"
    );
}

#[wasm_test]
fn counts_show_only_when_their_setting_is_on() {
    let upload = upload();
    let views = crate::model::count(1_234, "view");
    let likes = crate::model::count(56, "like");
    let plain = metadata(&upload, settings(false, false), NOW);
    assert_eq!(plain, format!("{} · 2h ago", UploadKind::Video.label()));
    let both = metadata(&upload, settings(true, true), NOW);
    assert_eq!(both, format!("{plain} · {views} · {likes}"));
    assert_eq!(
        metadata(&upload, settings(false, true), NOW),
        format!("{plain} · {likes}")
    );
}
