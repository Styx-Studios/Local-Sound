//! Video track: the Edit window lane for video clips.
//!
//! Local Sound does not decode pictures (`localsound-video` and `craft-media` are not ported), so
//! the lane draws what the session holds for each clip: its name and its length in the transport's
//! format. The movie's own metadata is only what `Session::videos` stores.

use crate::edit_window::x_of;
use crate::theme::regular;
use egui::{Align2, Color32, Painter, Rect, pos2};
use localsound_model::{ClipContent, Session, Track};
use localsound_time::{Samples, format_length};

/// `edit.flags` key set while the Video track is offline (Options › Video Track Online).
pub const OFFLINE_FLAG: &str = "video.offline";

/// True unless Options › Video Track Online is off.
pub fn online(s: &Session) -> bool {
    !s.edit.flag(OFFLINE_FLAG)
}

/// Movie time (seconds) shown at timeline position `at` by a video clip, including the session's
/// Video Sync Offset (positive delays the picture).
pub fn movie_secs(s: &Session, clip_start: Samples, offset: Samples, at: Samples) -> f64 {
    let sync = s.edit.value("video.sync_offset", 0.0);
    let sync = if sync.is_finite() { sync } else { 0.0 };
    (at.saturating_sub(clip_start).saturating_add(offset) as f64 - sync) / s.sample_rate.as_f64().max(1.0)
}

/// Draw each video clip's name and length inside its lane (called from the Edit window's track
/// row, after the clip blocks are painted). No picture, texture or decoder is involved.
pub fn draw_lane(painter: &Painter, s: &Session, track: &Track, tl: Rect, lane: Rect) {
    // The clip header band draws the name when the lane is tall enough (see `draw_clip`); below it
    // is where the name and length go here.
    let name_h = if lane.height() >= 40.0 && s.edit.flag("view.clip.name") { 13.0 } else { 0.0 };
    for clip in track.clips() {
        let ClipContent::Video { source, .. } = clip.content else { continue };
        let x0 = x_of(s, tl, clip.start);
        let x1 = x_of(s, tl, clip.end()).max(x0 + 1.0);
        let r = Rect::from_min_max(pos2(x0 + 1.0, lane.min.y + 1.0), pos2(x1 - 1.0, lane.max.y - 1.0));
        let vis = r.intersect(lane);
        if vis.width() < 2.0 || vis.height() < 6.0 {
            continue;
        }
        let p = painter.with_clip_rect(vis);
        if s.video(source).is_none() {
            p.text(vis.center(), Align2::CENTER_CENTER, "movie missing from session", regular(10.0), Color32::from_rgb(220, 120, 120));
            continue;
        }
        let body = Rect::from_min_max(pos2(vis.min.x, vis.min.y + name_h), vis.max);
        let length = format_length(clip.start, clip.length, s.edit.main_counter, s.sample_rate, &s.tempo, s.frame_rate);
        let (name_color, length_color) = (Color32::from_gray(215), Color32::from_gray(165));
        if name_h > 0.0 {
            // The header band already shows the name.
            p.text(body.center(), Align2::CENTER_CENTER, length, regular(10.0), length_color);
        } else if body.height() >= 22.0 {
            p.text(pos2(body.center().x, body.center().y - 7.0), Align2::CENTER_CENTER, clip.name.as_str(), regular(10.5), name_color);
            p.text(pos2(body.center().x, body.center().y + 7.0), Align2::CENTER_CENTER, length, regular(10.0), length_color);
        } else {
            p.text(body.center(), Align2::CENTER_CENTER, format!("{}  {length}", clip.name), regular(10.0), name_color);
        }
    }
}
