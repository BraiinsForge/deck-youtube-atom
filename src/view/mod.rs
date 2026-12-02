//! The card: a plain function of what `Show` gathers, so it builds without a host.

use bmc_wasm_sdk::{
    BitmapId, Color, CrossAlign, Draw, DrawAssets, FontWeight, FormatDateOpts, GRAY_10, Node,
    QrStyle, Svg, SystemTime, TextAlign, TextOverflow, WHITE, canvas, center, col, format_date,
    include_svg, props, row, spacer, style, text, touchable,
};

use crate::model::{Upload, count, display_name, elapsed, fit_native};
use crate::settings::Settings;
use crate::{Platform, Social};

const INK: Color = Color::from_hex(0x10_12_18);
const MUTED: Color = Color::from_hex(0xA0_A9_B9);

const INSTAGRAM: Svg = include_svg!("assets/instagram.svg");
const TWITCH: Svg = include_svg!("assets/twitch.svg");

fn social_icon(platform: Platform) -> &'static Svg {
    match platform {
        Platform::Instagram => &INSTAGRAM,
        Platform::Twitch => &TWITCH,
    }
}

#[derive(Clone, Copy)]
pub(crate) enum Thumbnail {
    Shown { bitmap: BitmapId, w: f32, h: f32 },
    Unavailable,
}

/// The upload the card is about, with what is loaded of its pictures.
pub(crate) struct Current<'a> {
    pub upload: &'a Upload,
    pub thumbnail: Thumbnail,
    pub backdrop: Option<BitmapId>,
}

/// The rotation's dots: how many uploads rotate and which one is shown.
#[derive(Clone, Copy)]
pub(crate) struct Dots {
    pub count: usize,
    pub turn: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Layout {
    Wide,
    Compact,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Status {
    /// No valid source: the widget never checks.
    NoSource,
    Loading,
    /// The last check failed; `data_from` is when the data on screen was fetched.
    Failed {
        data_from: Option<i64>,
    },
    Listed,
}

pub(crate) struct Card<'a> {
    pub width: f32,
    pub height: f32,
    pub now: i64,
    pub name: &'a str,
    pub current: Option<Current<'a>>,
    pub dots: Option<Dots>,
    pub avatar: Option<BitmapId>,
    pub socials: &'a [Social],
    pub status: Status,
    pub settings: Settings,
}

fn label(draws: &mut Vec<Draw>, rect: [f32; 4], value: &str, size: u32, color: Color) {
    draws.push(Draw::autofit_text(
        rect[0],
        rect[1],
        rect[2],
        rect[3],
        value,
        style!(size: size, color: color, max_width: rect[2].max(1.0) as u32),
    ));
}

fn age(now: i64, time: i64) -> String {
    let Some(secs) = elapsed(now, time) else {
        return format_date(SystemTime { unix_secs: time }, FormatDateOpts::default());
    };
    if secs < 60 {
        "just now".into()
    } else if secs < 3600 {
        format!("{}m ago", secs / 60)
    } else if secs < 86400 {
        format!("{}h ago", secs / 3600)
    } else {
        format!("{}d ago", secs / 86400)
    }
}

/// The blurred thumbnail across the screen, under a veil dark enough for the text above it.
fn backdrop(bitmap: Option<BitmapId>, width: f32, height: f32) -> Vec<Draw> {
    bitmap.map_or_else(Vec::new, |bitmap| {
        vec![
            Draw::bitmap_id(0.0, 0.0, width, height, Some(bitmap)),
            Draw::rect(0.0, 0.0, width, height, INK.with_alpha(0.85)),
        ]
    })
}

/// A filled rectangle at the canvas origin with round corners of radius `r`.
fn rounded_rect(w: f32, h: f32, r: f32, color: Color) -> [Draw; 6] {
    [
        Draw::rect(r, 0.0, w - 2.0 * r, h, color),
        Draw::rect(0.0, r, w, h - 2.0 * r, color),
        Draw::circle(r, r, r, color),
        Draw::circle(w - r, r, r, color),
        Draw::circle(r, h - r, r, color),
        Draw::circle(w - r, h - r, r, color),
    ]
}

/// An empty column of the given height, for one-sided vertical spacing.
fn fixed_height(height: f32) -> Node {
    col(props!(height: height), [])
}

/// The failed-check line under the handles.
const STATUS_H: f32 = 22.0;

/// An empty row of the given width, for one-sided horizontal spacing.
fn fixed_width(width: f32) -> Node {
    row(props!(width: width), [])
}

/// The touch key of the thumbnail, which moves on to the next upload.
pub(crate) const NEXT: &str = "next";
/// The rotation's dots: radius, distance between centres and gap under the thumbnail's box.
const DOT_R: f32 = 4.0;
const DOT_PITCH: f32 = 16.0;
const DOT_GAP: f32 = 14.0;

/// Wide, the gap left of the thumbnail's 4:3 box, as wide as the one above it.
const LEFT_INSET: f32 = 48.0;
/// Wide, the column of the name, title and handles; the QR code centres in what is left.
const TEXT_W: f32 = 400.0;
/// Wide, the lines the title box holds before its text shrinks.
const TITLE_LINES: f32 = 3.0;
/// The smallest size Meta allows the Instagram glyph; every logo matches it.
const ICON: f32 = 29.0;
/// The clear space Twitch and Meta ask around a logo: half its width, rounded up.
const ICON_GAP: f32 = 15.0;
/// A handle's icon with the gap after it.
const HANDLE_ICON_W: f32 = ICON + ICON_GAP;
/// Wide, from a handle to the next icon: twice the clear space, so each icon reads with its own handle.
const PAIR_GAP: f32 = 2.0 * ICON_GAP;
/// Wide, the least space the handles leave before the QR code when they grow into the gap beside it.
const QR_CLEARANCE: f32 = 24.0;
/// Compact, the strip under the thumbnail that holds two handles.
const COMPACT_FOOTER_H: f32 = 8.0 + 2.0 * ICON + 6.0;

pub(crate) fn title(card: &Card) -> String {
    let text = match (&card.current, card.status) {
        (Some(current), _) => current.upload.title.as_str(),
        (None, Status::NoSource) => "Add a channel ID in settings.",
        (None, Status::Failed { .. }) => "YouTube unavailable. Retrying…",
        (None, Status::Listed) => "No matching uploads.",
        (None, Status::Loading) => "Checking this channel…",
    };
    display_name(text, "Untitled video")
}

/// Only a failed check takes a line, and only on a wide card.
pub(crate) fn failure(card: &Card, layout: Layout) -> Option<String> {
    match card.status {
        Status::Failed {
            data_from: Some(time),
        } if layout == Layout::Wide => Some(format!(
            "Last check failed · data from {}",
            age(card.now, time)
        )),
        Status::Failed { data_from: None } if layout == Layout::Wide => {
            Some("Last check failed · retrying".to_owned())
        }
        Status::Failed { .. } | Status::NoSource | Status::Loading | Status::Listed => None,
    }
}

pub(crate) fn metadata(upload: &Upload, settings: Settings, now: i64) -> String {
    let mut parts = vec![upload.kind.label().to_owned(), age(now, upload.published)];
    if settings.show_views {
        parts.extend(upload.views.map(|n| count(n, "view")));
    }
    if settings.show_likes {
        parts.extend(upload.likes.map(|n| count(n, "like")));
    }
    parts.join(" · ")
}

pub(crate) fn card(card: &Card) -> Node {
    let width = card.width - 24.0;
    let height = card.height - 24.0;
    let left_w = ((width - 20.0) * 0.5).floor();
    let right_w = width - left_w - 20.0;
    let content_h = height;
    let layout = if right_w >= 280.0 && content_h >= 300.0 {
        Layout::Wide
    } else {
        Layout::Compact
    };
    let wide = layout == Layout::Wide;
    let video = card.current.as_ref().map(|c| c.upload);
    let mut picture = vec![];
    let image_area_h = if wide {
        content_h
    } else {
        (content_h - COMPACT_FOOTER_H).max(1.0)
    };
    // A fixed 4:3 box, so a video's wide cut and a Short's tall one leave the layout as it is.
    let (image_w, image_h) = fit_native(left_w, image_area_h, 480.0, 360.0);
    let image_top = ((image_area_h - image_h) / 2.0).floor();
    if let Some(current) = &card.current {
        match current.thumbnail {
            Thumbnail::Shown {
                bitmap,
                w: pw,
                h: ph,
            } => {
                let (w, h) = fit_native(image_w, image_h, pw, ph);
                // Wide, the picture centres in its box, so the block sits on the screen's middle line.
                let y = if wide {
                    image_top + ((image_h - h) / 2.0).floor()
                } else {
                    image_top
                };
                let x = ((image_w - w) / 2.0).floor();
                picture.push(Draw::bitmap_id(x, y, w, h, Some(bitmap)));
            }
            Thumbnail::Unavailable => {
                label(
                    &mut picture,
                    [8.0, image_top, left_w - 16.0, image_h],
                    "Thumbnail unavailable",
                    18,
                    MUTED,
                );
            }
        }
    }
    if let Some(Dots { count, turn }) = card.dots
        && image_top + image_h + DOT_GAP + 2.0 * DOT_R <= content_h
    {
        let first = (image_w - count.saturating_sub(1) as f32 * DOT_PITCH) / 2.0;
        for index in 0..count {
            let color = if index == turn {
                GRAY_10
            } else {
                MUTED.with_alpha(0.5)
            };
            picture.push(Draw::circle(
                first + index as f32 * DOT_PITCH,
                image_top + image_h + DOT_GAP + DOT_R,
                DOT_R,
                color,
            ));
        }
    }
    let column_w = (right_w - 24.0).max(100.0);
    let edge = if wide { 180.0 } else { 66.0 };
    // The padding and the code's own quiet zone together keep the 4-module margin scanners need.
    let pad = if wide { 12.0 } else { 6.0 };
    let card_w = edge + 2.0 * pad;
    let caption_h = if wide { 28.0 } else { 18.0 };
    let card_h = card_w + caption_h;
    let mut qr = vec![];
    if let Some(video) = video {
        qr.extend(rounded_rect(card_w, card_w, pad, WHITE));
        qr.push(Draw::qr(
            pad,
            pad,
            edge,
            &format!("https://youtu.be/{}", video.id),
            QrStyle::default(),
        ));
        qr.push(Draw::text(card_w / 2.0, card_w + 6.0, "Scan to watch",
            style!(size: if wide { 16 } else { 11 }, color: GRAY_10, align: TextAlign::Center, max_width: card_w as u32)));
    }
    // The wide layout anchors to actual thumbnail pixels. Compact layouts
    // keep fixed controls visible without introducing any scroll region.
    let block_h = if wide { image_h.max(238.0) } else { content_h };
    // The text starts level with a video's picture; a Short's taller one reaches past it either way.
    let top = if wide {
        image_top + ((image_h - (image_w * 9.0 / 16.0).floor()) / 2.0).floor()
    } else {
        0.0
    };
    let upper_h = (block_h - card_h - 12.0).max(36.0);
    let name_h = if wide {
        if upper_h >= 100.0 { 36.0 } else { 22.0 }
    } else {
        18.0
    };
    let heading_gap = if wide { 14.0 } else { 7.0 };
    let metadata_h = if wide { 32.0 } else { 14.0 };
    let text_w = if wide { TEXT_W } else { column_w };
    let handles = card
        .socials
        .iter()
        .map(|s| (social_icon(s.platform), s.handle.as_ref()))
        .collect::<Vec<_>>();
    if !wide {
        // Small screens reserve the left-column footer for handles.
        let mut y = content_h - COMPACT_FOOTER_H + 8.0;
        for (icon, handle) in &handles {
            picture.push(Draw::svg(0.0, y, ICON, ICON, icon, WHITE));
            // A 16 px line is about 20 px tall; this centres it on the icon.
            picture.push(Draw::text(HANDLE_ICON_W, y + (ICON - 20.0) / 2.0, *handle,
                style!(size: 16, color: GRAY_10, max_width: (column_w - HANDLE_ICON_W).max(1.0) as u32, text_overflow: TextOverflow::Ellipsis)));
            y += ICON + 6.0;
        }
    }
    let failure = failure(card, layout);
    let status_h = if failure.is_some() { STATUS_H } else { 0.0 };
    let font = if right_w > 450.0 {
        26
    } else if wide {
        21
    } else {
        14
    };
    let title_h = if wide {
        (font as f32 * 1.2 * TITLE_LINES).ceil()
    } else {
        upper_h - name_h - heading_gap - metadata_h
    }
    .max(12.0);
    let clean_title = title(card);
    let title = canvas(
        props!(width: text_w, height: title_h),
        [Draw::autofit_text(
            0.0,
            0.0,
            text_w,
            title_h,
            clean_title,
            style!(size: font, color: GRAY_10, line_height: 1.2, max_width: text_w as u32),
        )],
    );
    let metadata = card
        .current
        .as_ref()
        .map(|c| metadata(c.upload, card.settings, card.now))
        .unwrap_or_default();
    let metadata = text(
        metadata,
        style!(size: if wide { 20 } else { 11 }, color: MUTED,
        width: text_w, height: metadata_h - if wide { 4.0 } else { 2.0 }, max_width: text_w as u32, text_overflow: TextOverflow::Ellipsis),
    );
    let avatar = card.avatar;
    // The name's letters sit low in their line, so a smaller picture drops to meet their middle.
    let avatar_drop = (name_h * 0.11).round();
    let avatar_d = name_h - avatar_drop;
    let name_w = if avatar.is_some() {
        text_w - avatar_d - 10.0
    } else {
        text_w
    };
    let name_text = |w: f32| {
        text(
            card.name,
            style!(size: if name_h > 22.0 { 30 } else if wide { 20 } else { 16 }, weight: FontWeight::BOLD,
        color: GRAY_10, width: w, height: name_h, max_width: w as u32, text_overflow: TextOverflow::Ellipsis),
        )
    };
    let name = match avatar {
        Some(bitmap) => row(
            props!(width: text_w, height: name_h, gap: 10.0),
            [
                canvas(
                    props!(width: avatar_d, height: name_h),
                    [Draw::bitmap_id(
                        0.0,
                        avatar_drop,
                        avatar_d,
                        avatar_d,
                        Some(bitmap),
                    )],
                ),
                name_text(name_w),
            ],
        ),
        None => name_text(name_w),
    };
    let content = if wide {
        // Half the slack sits before the QR code; the handles may take it, the title and the name may not.
        let before_qr = (width - LEFT_INSET - image_w - 20.0 - text_w - card_w).max(0.0) / 2.0;
        let handles_extra = (before_qr - QR_CLEARANCE).max(0.0);
        let socials = |w: f32| {
            // Each handle gets an equal share of what its icon and the gaps leave.
            let count = handles.len() as f32;
            let handle_w =
                ((w - count * HANDLE_ICON_W - (count - 1.0) * PAIR_GAP) / count).max(1.0);
            let pairs = handles.iter().map(|(icon, handle)| {
                row(props!(gap: ICON_GAP, cross_align: CrossAlign::Center), [
                    canvas(props!(width: ICON, height: ICON), [Draw::svg(0.0, 0.0, ICON, ICON, icon, WHITE)]),
                    text(*handle, style!(size: 22, color: GRAY_10, max_width: handle_w as u32, text_overflow: TextOverflow::Ellipsis)),
                ])
            });
            row(
                props!(width: w, gap: PAIR_GAP, cross_align: CrossAlign::Center),
                pairs.collect::<Vec<_>>(),
            )
        };
        let mut column = vec![fixed_height(top)];
        match avatar.filter(|_| !handles.is_empty()) {
            // The picture grows to span the name and the handles beside it.
            Some(bitmap) => {
                let header_h = name_h + 6.0 + ICON;
                let picture_d = header_h - 6.0;
                let side_w = text_w - picture_d - 12.0;
                column.push(row(props!(width: text_w + handles_extra, height: header_h, gap: 12.0, cross_align: CrossAlign::Center), [
                    canvas(props!(width: picture_d, height: picture_d), [Draw::bitmap_id(0.0, 0.0, picture_d, picture_d, Some(bitmap))]),
                    col(props!(width: side_w + handles_extra), [name_text(side_w), fixed_height(6.0), socials(side_w + handles_extra)]),
                ]));
            }
            None => {
                column.push(name);
                if !handles.is_empty() {
                    column.push(fixed_height(heading_gap));
                    column.push(socials(text_w + handles_extra));
                }
            }
        }
        let status = failure.map(|label| {
            Draw::text(
                0.0,
                0.0,
                label,
                style!(size: 13, color: MUTED, max_width: text_w as u32),
            )
        });
        row(
            props!(width: width, height: content_h),
            [
                fixed_width(LEFT_INSET),
                touchable(NEXT, props!(width: image_w, height: content_h), picture),
                fixed_width(20.0),
                col(props!(width: text_w + handles_extra), {
                    column.extend([
                        fixed_height(heading_gap),
                        metadata,
                        fixed_height(8.0),
                        title,
                        canvas(props!(width: text_w, height: status_h), status),
                    ]);
                    column
                }),
                fixed_width(before_qr - handles_extra),
                col(
                    props!(width: card_w, height: content_h),
                    [
                        spacer(1.0),
                        canvas(props!(width: card_w, height: card_h), qr),
                        spacer(1.0),
                    ],
                ),
                spacer(1.0),
            ],
        )
    } else {
        let heading = col(
            props!(width: column_w, height: upper_h),
            [
                name,
                fixed_height(heading_gap),
                title,
                fixed_height(2.0),
                metadata,
            ],
        );
        let lower = row(
            props!(width: column_w),
            [
                spacer(1.0),
                canvas(props!(width: card_w, height: card_h), qr),
            ],
        );
        row(
            props!(width: image_w + 20.0 + column_w, height: content_h, gap: 20.0),
            [
                touchable(NEXT, props!(width: image_w, height: content_h), picture),
                col(
                    props!(width: column_w),
                    [fixed_height(top), heading, fixed_height(12.0), lower],
                ),
            ],
        )
    };
    center(
        props!(background: INK),
        [
            canvas(
                props!(width: card.width, height: card.height, inset_top: 0.0, inset_left: 0.0),
                backdrop(
                    card.current.as_ref().and_then(|c| c.backdrop),
                    card.width,
                    card.height,
                ),
            ),
            content,
        ],
    )
}

#[cfg(test)]
mod tests;
