#!/usr/bin/env python3
"""Write a capture fixture replaying a channel's Atom feed to a widget crate.

The crate's capture/source.json names the channel, playlist, content and picture address the widget
fetches. By default it replays capture/feed.xml, made up, and every thumbnail answers
capture/thumbnail.jpg, a drawn placeholder, as the channel picture answers capture/avatar.png, so no
third-party images get committed.
With --images, a thumbnail answers <dir>/<video id>.jpg where that file exists.
With --next-feed, the widget's next check gets that feed instead, and the frames are taken just
before and just after that check.
"""

import argparse
import base64
import gzip
import json
import xml.etree.ElementTree as ET
from datetime import datetime, timedelta
from pathlib import Path

ATOM = "{http://www.w3.org/2005/Atom}"
YT = "{http://www.youtube.com/xml/schemas/2015}"
MEDIA = "{http://search.yahoo.com/mrss/}"
# Long enough after the newest upload for the age label to count days.
AFTER_NEWEST = timedelta(days=3, hours=2)
# Mirrors CHECK_INTERVAL_MS in src/feed/mod.rs.
CHECK_MS = 5 * 60_000
# The made-up channel in the feeds, without its UC prefix, as their root carries it.
FEED_CHANNEL = "exampleChannel00000000"
DEFAULT_PARAMS = {
    "social_1_platform": "instagram",
    "social_1_handle": "@example",
    "social_2_platform": "twitch",
    "social_2_handle": "example",
    "show_views": True,
    "show_likes": True,
}


def avatar_fetch_url(address):
    """The address the widget fetches; mirrors avatar_url in src/model.rs."""
    head, _, file = address.strip().rpartition("/")
    return f"{head}/{file.split('=', 1)[0]}=s72-cc-rp"


def feed_fetch_url(source):
    """The address the widget fetches; mirrors Query::url in src/feed/mod.rs."""
    channel, playlist = source["channel"], source["playlist"]
    if playlist:
        return f"https://www.youtube.com/feeds/videos.xml?playlist_id={playlist}"
    prefix = {"videos": "UULF", "shorts": "UUSH"}.get(source["content"])
    if prefix:
        return f"https://www.youtube.com/feeds/videos.xml?playlist_id={prefix}{channel[2:]}"
    return f"https://www.youtube.com/feeds/videos.xml?channel_id={channel}"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("crate", type=Path, help="the widget crate's directory")
    parser.add_argument("--feed", type=Path)
    parser.add_argument("--next-feed", type=Path, help="the feed the next check answers")
    parser.add_argument("--images", type=Path)
    parser.add_argument("--avatar", type=Path, help="PNG answering the channel picture")
    parser.add_argument("--param", action="append", default=[], metavar="KEY=VALUE",
                        help="override a widget param; integers are passed as numbers")
    parser.add_argument("--out", type=Path)
    args = parser.parse_args()
    capture = args.crate / "capture"
    feed = args.feed or capture / "feed.xml"
    avatar = args.avatar or capture / "avatar.png"
    out = args.out or capture / "fixtures/feed-v1.jsonl.gz"
    source = json.loads((capture / "source.json").read_text())
    if not source["channel"].startswith("UC"):
        raise SystemExit(f"capture/source.json's channel {source['channel']!r} does not start with UC")

    xml = feed.read_text()
    entries = ET.fromstring(xml).findall(f"{ATOM}entry")
    newest = max(datetime.fromisoformat(entry.findtext(f"{ATOM}published")) for entry in entries)

    manifest = json.loads((args.crate / "manifest.json").read_text())
    params = {key: param["default_value"] for key, param in manifest["params"].items()
              if "default_value" in param}
    params.update(DEFAULT_PARAMS)
    if "channel" in manifest["params"]:
        configured = {"channel": source["channel"], "playlist": source["playlist"],
                      "content_filter": source["content"], "avatar_url": source["avatar_url"]}
        params.update({key: value for key, value in configured.items() if value is not None})
    for override in args.param:
        key, value = override.split("=", 1)
        params[key] = int(value) if value.lstrip("-").isdigit() else value

    placeholder = (capture / "thumbnail.jpg").read_bytes()

    def answers(xml, at_ms):
        # Gives the root and every entry the crate's channel, so one set of feeds serves every crate.
        xml = xml.replace(FEED_CHANNEL, source["channel"][2:])
        yield {"at_ms": at_ms, "type": "fetch", "method": "GET", "url": feed_fetch_url(source), "status": 200,
               "headers": [["content-type", "text/xml; charset=UTF-8"]], "body": {"text": xml}}
        for entry in ET.fromstring(xml).findall(f"{ATOM}entry"):
            thumbnail = entry.find(f"{MEDIA}group/{MEDIA}thumbnail")
            if thumbnail is None:
                continue
            image = args.images / f"{entry.findtext(f'{YT}videoId')}.jpg" if args.images else None
            body = image.read_bytes() if image and image.exists() else placeholder
            yield {"at_ms": at_ms + 100, "type": "fetch", "method": "GET", "url": thumbnail.get("url"),
                   "status": 200, "headers": [["content-type", "image/jpeg"]],
                   "body": {"b64": base64.b64encode(body).decode()}}

    header = {
        "time": (newest + AFTER_NEWEST).isoformat(),
        "initial_params": params,
        "initial_system": {"settings": {"timezone": "Europe/Prague"}},
    }
    events = list(answers(xml, 100))
    if isinstance(source["avatar_url"], str):
        events.append({"at_ms": 200, "type": "fetch", "method": "GET", "url": avatar_fetch_url(source["avatar_url"]),
                       "status": 200, "headers": [["content-type", "image/png"]],
                       "body": {"b64": base64.b64encode(avatar.read_bytes()).decode()}})
    if args.next_feed:
        # Replay answers repeated fetches of one address in recorded order, whatever their at_ms.
        events += [{"at_ms": CHECK_MS - 10_000, "type": "capture"},
                   *answers(args.next_feed.read_text(), CHECK_MS),
                   {"at_ms": CHECK_MS + 6_000, "type": "capture"}]
    else:
        events.append({"at_ms": 2000, "type": "capture"})
    lines = "".join(json.dumps(line, ensure_ascii=False) + "\n" for line in [header, *events])
    out.parent.mkdir(parents=True, exist_ok=True)
    # mtime=0 keeps the file byte-identical across regenerations.
    out.write_bytes(gzip.compress(lines.encode(), mtime=0))


if __name__ == "__main__":
    main()
