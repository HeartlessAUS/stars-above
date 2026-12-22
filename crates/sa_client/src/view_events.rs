//! # The camera's view in recordings (fix run 10c)
//!
//! **What it's for.** A recording (`recorder.rs`) holds everything the SERVER needs to play a session again, but not
//! what the window showed: how far the camera was zoomed and whether the free camera (F4) was looking somewhere else.
//! Window-cost bug reports depend on it (E-0062: 7 ms of window work at zoom 2 with an empty screen could not be
//! replayed, because a replay drew at the scenario's own zoom). So the window now writes **view events** into the
//! recording and the gameplay log when the view changes, and an agent window's `--replay` applies them:
//!
//! ```text
//!   game window, every frame: ViewEvent::of(camera, free camera?) ─► ViewWatch::changed? ─► Session::note_view
//!        ─► the recording (RecEvent::View, between two ticks) and the gameplay log ("view: zoom 2 …")
//!   agent window --replay: Replay meets RecEvent::View ─► holds it ─► the window applies it to its camera
//! ```
//!
//! **What a view is:** the zoom step you chose with the wheel, the wheel's offset on top of "zoom out as you climb"
//! (riding), whether the free camera is on, and where it looks. Following the player, the place comes from the player,
//! so only the zoom matters; with the free camera the place is written when it has moved `dev.recorder_view_px` world
//! pixels since it was last written (panning writes a few events a second, not one a frame).
//!
//! **Old recordings** have no view events and replay exactly as before (the new kind is appended to `RecEvent`, so
//! the old kinds keep their bytes; `recorder.rs` tests pin that). A view event never reaches the server, so it can't
//! change a check hash or a fingerprint.

use crate::camera::{ViewCamera, ZOOMS, nearest_zoom_index};
use serde::{Deserialize, Serialize};

/// What the window's camera showed (see the file header).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct ViewEvent {
    /// Your own zoom step (screen pixels per world pixel): what the wheel picked.
    pub zoom: f64,
    /// Riding with "zoom out as you climb": the wheel's steps on top of the height rule's step (+ = in).
    pub offset: i32,
    /// The free camera (F4) is on.
    pub free: bool,
    /// Where the camera looks (world px, the screen's middle). Used only with the free camera.
    pub at: (f64, f64),
}

impl ViewEvent {
    /// The view `cam` shows now (`free` = the free camera is on).
    pub fn of(cam: &ViewCamera, free: bool) -> ViewEvent {
        ViewEvent {
            zoom: ZOOMS[cam.chosen_index.min(ZOOMS.len() - 1)],
            offset: cam.offset,
            free,
            at: (cam.x, cam.y),
        }
    }

    /// Put this view on `cam` and return whether the free camera is on. The zoom then glides there as it does when
    /// you turn the wheel; the height rule (riding) adds the offset on its next frame.
    pub fn apply(&self, cam: &mut ViewCamera) -> bool {
        cam.chosen_index = nearest_zoom_index(self.zoom);
        cam.offset = self.offset;
        if !cam.following_height {
            cam.zoom_index = cam.chosen_index;
        }
        if self.free {
            (cam.x, cam.y) = self.at;
        }
        self.free
    }

    /// The gameplay log's line, e.g. "view: zoom 2 (wheel offset 0), free camera off".
    pub fn words(&self) -> String {
        let free = if self.free {
            format!("on at ({:.0}, {:.0})", self.at.0, self.at.1)
        } else {
            "off".to_string()
        };
        format!(
            "view: zoom {} (wheel offset {}), free camera {free}",
            self.zoom, self.offset
        )
    }
}

/// Decides when the view has changed enough to write down (see the file header). One per window.
#[derive(Clone, Debug, Default)]
pub struct ViewWatch {
    /// The last view written, and the world (session generation) it was written in.
    last: Option<(u32, ViewEvent)>,
}

impl ViewWatch {
    /// The view to write now, if any: the first view in a world (`generation`), a new zoom, offset or free-camera
    /// switch, or the free camera having moved at least `move_px` world px since the last view written.
    pub fn changed(&mut self, now: ViewEvent, generation: u32, move_px: f64) -> Option<ViewEvent> {
        let write = match self.last {
            None => true,
            Some((g, _)) if g != generation => true,
            Some((_, was)) => {
                let moved = (now.at.0 - was.at.0).hypot(now.at.1 - was.at.1);
                now.zoom != was.zoom
                    || now.offset != was.offset
                    || now.free != was.free
                    || (now.free && moved >= move_px.max(0.0))
            }
        };
        if write {
            self.last = Some((generation, now));
        }
        write.then_some(now)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cam() -> ViewCamera {
        ViewCamera::new(100.0, 50.0, 1.0)
    }

    /// The first view of a world is written, the same view again isn't, a zoom change is, and a new world writes it
    /// again.
    #[test]
    fn only_changes_are_written() {
        let mut w = ViewWatch::default();
        let mut c = cam();
        assert!(w.changed(ViewEvent::of(&c, false), 1, 64.0).is_some());
        assert!(w.changed(ViewEvent::of(&c, false), 1, 64.0).is_none());
        c.x += 500.0; // following the player: the place doesn't count
        assert!(w.changed(ViewEvent::of(&c, false), 1, 64.0).is_none());
        c.chosen_index += 1;
        assert!(w.changed(ViewEvent::of(&c, false), 1, 64.0).is_some());
        assert!(w.changed(ViewEvent::of(&c, false), 2, 64.0).is_some());
    }

    /// With the free camera on, its place is written once it has moved far enough, not every frame.
    #[test]
    fn the_free_camera_is_written_every_few_pixels() {
        let mut w = ViewWatch::default();
        let mut c = cam();
        assert!(w.changed(ViewEvent::of(&c, true), 1, 64.0).is_some());
        let mut written = 0;
        for _ in 0..100 {
            c.x += 4.0; // 400 px in all, 4 px a frame
            written += w.changed(ViewEvent::of(&c, true), 1, 64.0).is_some() as u32;
        }
        assert_eq!(written, 6, "every 64 px of 400");
    }

    /// A view put on a fresh camera reads back as the same view (zoom, offset, free camera and its place).
    #[test]
    fn a_view_survives_being_applied() {
        let mut c = cam();
        c.chosen_index = 4;
        c.offset = -2;
        (c.x, c.y) = (1234.0, -567.5);
        let v = ViewEvent::of(&c, true);
        let mut other = ViewCamera::new(0.0, 0.0, 8.0);
        assert!(v.apply(&mut other));
        assert_eq!(ViewEvent::of(&other, true), v);
        assert_eq!(other.target_zoom(), v.zoom);
        assert!(v.words().contains("zoom 3"));
    }
}
