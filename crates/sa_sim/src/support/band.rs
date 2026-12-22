//! # The support band: blocks in the air over the planet (Spike 1 bridge run 3, L2; plan G-0025)
//!
//! **What it's for.** Since the bridge you can build in the sky. Hearty's rule (Q-0029, `sky.blocks_hold`): **above
//! the edge of space** blocks stay where you leave them (in orbit, like asteroids); **below it**, in the air over the
//! planet, the normal crumble rule (an unsupported shelf breaks off and falls). So support (what holds blocks up,
//! `support.rs`) must reach up from the planet strip to the edge of space: the **band**.
//!
//! ```text
//!   block rows (y down; one chunk row = 8 block rows)
//!   cy_top × 8 ── the band's top chunk row starts here (whole chunk rows, so counting stays per chunk)
//!      …           above the lid: blocks hold themselves (in orbit); support marks them weak, they link to nothing
//!   lid row    ── line − 1: the first block row above the edge of space. A strong block here (≥ hold_px rock
//!                 pixels) holds itself, so for support it's an ANCHOR: band blocks can hang from it (the top-edge rule)
//!   line       ── the edge of space's block row: from here down, the normal rule
//!      …           the band (sky rows below the edge of space)
//!   row 0      ── y = 0: the planet strip, exactly as before
//! ```
//!
//! **When it exists.** Only when needed: the server gives the line ([`Support::set_sky_line`]; None = "anywhere in the
//! sky" holds, no band ever), and the first time a sky chunk in the band's rows is stored, the next update builds the
//! band (counting every block again and one full sweep, like a hold-line change). When the edge of space moves, the
//! band is built again for the new line. An untouched sky has no band and costs nothing. A world that already has
//! blocks there (sky-lab, a loaded save) gets its band while the server is made ([`Support::with_sky_line`]).
//!
//! WHY anchors at the lid instead of searching above the line: above the line blocks hold themselves, so there's
//! nothing to search; one row of anchors is all the band needs to know about them.

use super::{BlockPixels, Kind, Support, SupportTuning};
use sa_world::{BLOCKS_PER_CHUNK, MaterialTable, World};

/// How a block row is treated (see the file header).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum RowRule {
    /// Above the lid (in orbit): holds itself; weak for support, links to nothing.
    AboveLid,
    /// The first row above the edge of space: a strong block here is an anchor.
    Lid,
    /// The band below the edge of space, and the planet strip: the normal rule.
    Normal,
}

/// The lid's kind for a block's pixels: an anchor if it holds bedrock or at least `hold_px` rock pixels (it holds
/// itself, so it can hold up what hangs from it), else weak.
pub(super) fn lid_kind(p: &BlockPixels, t: &SupportTuning) -> Kind {
    if p.bedrock || p.rock as u32 >= t.hold_px {
        Kind::Anchor
    } else {
        Kind::Weak
    }
}

/// The band's top chunk row for an edge of space at block row `line` (the chunk row holding the lid, line − 1).
pub(super) fn top_chunk_row(line: i64) -> i64 {
    (line - 1).div_euclid(BLOCKS_PER_CHUNK)
}

/// The band the support grid should have now: `Some(line)` if a line is set, it's above y = 0, and the world has a
/// stored sky chunk in the band's chunk rows; else None (no band).
///
/// Spike 1 M3 run 5b (wrap-up finding 4): the band reaches no higher than one chunk row of air above the highest
/// stored sky chunk. Above that the sky is air (an unstored chunk reads as all air), so a taller band only adds air
/// to count and sweep: at the edge of space slider's top (8,000 px) a rebuild took ~190 ms instead of ~25 ms, every
/// time the slider moved. The capped band uses a stand-in line whose lid row is in that air row, so every block gets
/// exactly the kind and support it had (the band's proptest checks it against the uncapped reference), and moving
/// the edge of space anywhere above the stored sky changes nothing and rebuilds nothing.
///
/// Fix run 10c: the game now builds with [`band_with_headroom`] (this is its headroom-0 case); this one stays as the
/// tests' name for the old rule.
#[cfg(test)]
pub(super) fn band_wanted(line: Option<i64>, world: &World) -> Option<i64> {
    band_with_headroom(line, world, 0)
}

/// Fix run 10c (E-0062): the band to BUILD: like [`band_wanted`], but with `headroom` more chunk rows of air above the
/// highest stored sky chunk (still never above the real edge of space: there the real line is used, as before).
/// WHY: a body rising through the sky stores a new sky chunk row every 64 px, and each new row made the band "wanted"
/// one row taller, so the whole support grid was built again (~20 ms in Hearty's build, 11 times in 3 s in E-0062).
/// With headroom the band is built a few rows taller at once, so a rising body rebuilds it once every `headroom + 1`
/// rows. Rows of air are weak and link to nothing, so every block gets exactly the kind and support it gets from
/// [`band_wanted`]'s band (the band's proptest checks it). 0 = exactly [`band_wanted`].
pub(super) fn band_with_headroom(line: Option<i64>, world: &World, headroom: u32) -> Option<i64> {
    let line = line.filter(|&l| l < 0)?;
    let lowest = world.sky().lowest_row()?;
    if lowest < top_chunk_row(line) {
        return None;
    }
    // The chunk row of air just above the highest stored one, `headroom` rows higher still.
    let air_row = world.sky().highest_row()? - 1 - headroom as i64;
    Some(if top_chunk_row(line) < air_row {
        air_row * BLOCKS_PER_CHUNK + 1 // the stand-in line: its lid is the air row's first block row
    } else {
        line
    })
}

/// Fix run 10c (E-0062): may the band `built` stay, or must support be built again? It may stay when it is the band
/// [`band_with_headroom`] gives for SOME headroom from 0 to `headroom`: then it covers every stored sky chunk with at
/// least one row of air above, isn't taller than a fresh build would make it, and (as the 0 case) gives exactly
/// [`band_wanted`]'s answers. With `headroom` 0 this is exactly the old rule (`built == band_wanted`), so nothing
/// changes when the setting is 0.
pub(super) fn band_fits(
    built: Option<i64>,
    line: Option<i64>,
    world: &World,
    headroom: u32,
) -> bool {
    (0..=headroom).any(|h| band_with_headroom(line, world, h) == built)
}

/// How many chunk rows above y = 0 a band for `line` covers (0 without a band).
pub(super) fn band_chunk_rows(band: Option<i64>) -> i64 {
    band.map_or(0, |line| -top_chunk_row(line))
}

impl Support {
    /// [`Support::new`] that already knows the sky line (see [`Support::set_sky_line`]): a world that already holds
    /// sky blocks below the edge of space gets its band now, while the server is made or a save loads, instead of in
    /// its first tick. WHY: building the band takes about 35 ms (release build), a hitch inside a tick (it was the
    /// sky-soak's worst tick); the planet's own support is counted at load for the same reason. With no band wanted
    /// (an untouched sky, or "anywhere") this is exactly `Support::new` plus the line.
    pub fn with_sky_line(
        world: &World,
        table: &MaterialTable,
        t: &SupportTuning,
        line: Option<i64>,
    ) -> Support {
        Support::build(
            world,
            table,
            t,
            line,
            band_with_headroom(line, world, t.band_headroom_rows),
        )
    }

    /// Where the edge of space is, as a block row (`floor(edge y ÷ 8)`), or None when sky blocks hold themselves
    /// anywhere (`sky.blocks_hold` = anywhere ⚠). The server calls this every tick before [`Support::update`]; a new
    /// line (or the first sky chunk stored under it) makes the next update build the band again.
    pub fn set_sky_line(&mut self, line: Option<i64>) {
        self.line = line;
    }

    /// The line the band was built for (None = no band now): for the F3 overlay and the harness.
    pub fn band_line(&self) -> Option<i64> {
        self.band
    }

    /// How many block rows above y = 0 the support grid covers now (0 = no band; the harness's `SupportBand`).
    pub fn band_rows(&self) -> i64 {
        band_chunk_rows(self.band) * BLOCKS_PER_CHUNK
    }
}

#[cfg(test)]
mod tests;
