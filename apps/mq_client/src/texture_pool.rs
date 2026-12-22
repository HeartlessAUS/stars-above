//! # Spare textures for pictures that are remade often (fix run 12, E-0048/E-0055)
//!
//! **What it's for.** In the harbour, the window remakes small pictures many times a second: a floating boat's
//! air pockets, a flooding boat's picture, its turned copies. Two things about the graphics card made that stutter,
//! both measured in the E-0063/E-0064 replays:
//! - **Making a new texture** held the window up ~5-7 ms each time (the graphics driver waits for the card).
//! - **Writing new pixels into a texture the card may still be drawing** (one used in the last frame or two, which the
//!   driver still holds in its queue) sometimes held the next frame up ~90-100 ms, a few times in 10 s.
//!
//! So a picture that is replaced hands its texture to a [`TexturePool`], tagged with the frame, and a new picture
//! takes a spare that has rested at least [`QUIET_FRAMES`] frames (so the card is surely done with it) and is big
//! enough. Only when none fits is a new texture made, with room to spare ([`roomy`]) so it fits later pictures too.
//! The pixels drawn are exactly the same: only the top-left corner of a texture is used (with a source rectangle).
//!
//! ```text
//!   new picture (w × h) ──► pool: a spare ≥ w × h that rested ≥ QUIET_FRAMES? ──yes──► write it there
//!                                                    └──no──► a new texture, sides rounded up to 16 px
//!   old picture's texture ──► pool (tagged with this frame; at most MAX_SPARE kept)
//! ```

use macroquad::prelude::*;

/// Frames a texture rests in the pool before it is written again. WHY 4: the graphics driver queues up to about
/// three frames ahead of the card, so a texture drawn four frames ago is surely finished with.
pub const QUIET_FRAMES: u64 = 4;
/// The most spare textures one pool keeps (more are let go).
pub const MAX_SPARE: usize = 48;

/// Spare textures waiting to be reused (see the file header).
#[derive(Default)]
pub struct TexturePool {
    /// Each spare and the frame it was handed in (0 = made fresh by [`TexturePool::refill`], never drawn).
    spare: Vec<(Texture2D, u64)>,
    /// Counts frames ([`TexturePool::next_frame`]).
    frame: u64,
    /// Sizes asked for this frame that no spare fitted (and whether exactly that size), for
    /// [`TexturePool::refill`].
    missed: Vec<(u16, u16, bool)>,
}

/// The most fresh textures [`TexturePool::refill`] makes in one frame.
pub const REFILL_PER_FRAME: usize = 2;

impl TexturePool {
    /// Call once a frame, before any picture is made.
    pub fn next_frame(&mut self) {
        self.frame += 1;
    }

    /// Call once a frame AFTER everything is drawn (just before the frame is shown): for each size asked for this
    /// frame that has no spare left to fit it, make a fresh texture (at most [`REFILL_PER_FRAME`]), ready for the
    /// next picture of that size. WHY at the end: making a texture makes the window wait for the graphics card; in
    /// the middle of a frame that wait pushed the rest of the frame past the screen's refresh (a late frame), while
    /// at the end the window waits for the screen anyway.
    pub fn refill(&mut self) {
        let asked = std::mem::take(&mut self.missed);
        let mut made = 0;
        for (w, h, exact) in asked {
            if made >= REFILL_PER_FRAME || self.spare.len() >= MAX_SPARE {
                break;
            }
            if self.spare.iter().any(|(t, _)| fits(t, w, h, exact)) {
                continue; // one is waiting already
            }
            let (tw, th) = if exact { (w, h) } else { (roomy(w), roomy(h)) };
            let t = Texture2D::from_rgba8(tw, th, &vec![0; tw as usize * th as usize * 4]);
            t.set_filter(FilterMode::Nearest);
            self.spare.push((t, 0));
            made += 1;
        }
    }

    /// Take back `texture` (its picture was replaced or dropped this frame); it rests [`QUIET_FRAMES`] frames before
    /// it is handed out again. Beyond [`MAX_SPARE`] it is let go.
    pub fn give(&mut self, texture: Texture2D) {
        if self.spare.len() < MAX_SPARE {
            self.spare.push((texture, self.frame));
        }
    }

    /// The smallest rested spare at least `w` × `h` (exactly that size with `exact`), out of the pool. Every size asked
    /// for is remembered, so [`TexturePool::refill`] can keep one ready for next time.
    pub fn take(&mut self, w: u16, h: u16, exact: bool) -> Option<Texture2D> {
        let frame = self.frame;
        self.missed.push((w, h, exact));
        let i = (self.spare.iter().enumerate())
            .filter(|(_, (t, given))| frame >= given + QUIET_FRAMES && fits(t, w, h, exact))
            .min_by_key(|(_, (t, _))| t.width() as u32 * t.height() as u32)
            .map(|(i, _)| i)?;
        Some(self.spare.swap_remove(i).0)
    }

    /// A texture at least `w` × `h` for a new picture: a rested spare, else a new see-through one with sides rounded
    /// up by [`roomy`]. Returns it and whether it is new (for the speed log).
    pub fn take_or_make(&mut self, w: u16, h: u16) -> (Texture2D, bool) {
        if let Some(t) = self.take(w, h, false) {
            return (t, false);
        }
        let (tw, th) = (roomy(w), roomy(h));
        let t = Texture2D::from_rgba8(tw, th, &vec![0; tw as usize * th as usize * 4]);
        t.set_filter(FilterMode::Nearest); // crisp pixels
        (t, true)
    }
}

/// Does texture `t` fit a `w` × `h` picture (exactly that size with `exact`)?
fn fits(t: &Texture2D, w: u16, h: u16, exact: bool) -> bool {
    let (tw, th) = (t.width() as u16, t.height() as u16);
    if exact {
        (tw, th) == (w, h)
    } else {
        tw >= w && th >= h
    }
}

/// A new pooled texture's side for a picture side of `n` px: one more (room for an edge copy, see
/// [`edge_padded`]) rounded up to a whole 16, so the next pictures (a pixel or two bigger as a ship turns or a pocket
/// grows) fit the same texture.
pub fn roomy(n: u16) -> u16 {
    (n + 1).div_ceil(16) * 16
}

/// `bytes` (a `w` × `h` RGBA picture) as a block `pw` × `ph` (`pw` is `w` or `w + 1`, likewise `ph`) whose extra
/// column and row repeat the picture's last column and row. WHY: a picture drawn from the corner of a bigger texture
/// can, at its very edge, sample one texel past the picture (a turned stand-in drawn at an angle); a texture of
/// exactly the picture's size repeats its edge there (the card clamps), so the copy gives the same pixel.
pub fn edge_padded(bytes: &[u8], (w, h): (u16, u16), (pw, ph): (u16, u16)) -> Vec<u8> {
    let (w, h, pw, ph) = (w as usize, h as usize, pw as usize, ph as usize);
    let mut out = Vec::with_capacity(pw * ph * 4);
    for y in 0..ph {
        let sy = y.min(h - 1);
        let row = &bytes[sy * w * 4..(sy + 1) * w * 4];
        out.extend_from_slice(row);
        if pw > w {
            out.extend_from_slice(&row[(w - 1) * 4..w * 4]);
        }
    }
    out
}

/// Write `bytes` (a `w` × `h` picture) into the top-left corner of `texture`, with the edge copy where there is room
/// ([`edge_padded`]). Draw it with a source rectangle of `w` × `h`.
pub fn fill_corner(texture: &Texture2D, bytes: &[u8], w: u16, h: u16) {
    let (pw, ph) = (
        (w + 1).min(texture.width() as u16),
        (h + 1).min(texture.height() as u16),
    );
    let image = Image {
        bytes: edge_padded(bytes, (w, h), (pw, ph)),
        width: pw,
        height: ph,
    };
    texture.update_part(&image, 0, 0, pw as i32, ph as i32);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roomy_sides_leave_space_for_the_edge_copy() {
        assert_eq!(roomy(1), 16);
        assert_eq!(roomy(15), 16);
        assert_eq!(roomy(16), 32, "16 px + the edge copy needs 17");
        assert_eq!(roomy(100), 112);
    }

    /// The extra column and row repeat the picture's edge, as the card's clamping would.
    #[test]
    fn the_edge_copy_repeats_the_last_column_and_row() {
        // 2 × 2 picture: pixels 1 2 / 3 4 (each pixel's four bytes all the same number).
        let px = |v: u8| [v; 4];
        let bytes: Vec<u8> = [px(1), px(2), px(3), px(4)].concat();
        let out = edge_padded(&bytes, (2, 2), (3, 3));
        let got: Vec<u8> = out.chunks(4).map(|p| p[0]).collect();
        assert_eq!(got, [1, 2, 2, 3, 4, 4, 3, 4, 4]);
        assert_eq!(
            edge_padded(&bytes, (2, 2), (2, 2)),
            bytes,
            "no room: as it is"
        );
    }
}
