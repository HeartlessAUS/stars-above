//! # Memory probe (Spike 1 bridge K0 / L6): how many bytes a fresh Spike 0 planet costs
//!
//! **What it's for.** The bridge plan (G-0025, "the numbers it must hit") promises that an untouched sky costs
//! nothing: a fresh Spike 0 planet's server and client memory may grow by less than 64 KB when the sky becomes real
//! world. This probe measures it, before (K0) and after (L6), the same way both times.
//!
//! **How.** This test binary installs its own memory allocator ([`Counting`]) that wraps the system's and keeps a
//! running total of the bytes currently allocated. Building something and reading the total before and after gives
//! the bytes that thing holds (its heap memory; the few bytes of the struct itself on the stack are left out).
//! WHY a test binary of its own: a `#[global_allocator]` replaces the allocator for the whole program, so it must live
//! where nothing else runs (each file under `tests/` is its own program).
//!
//! Run: `cargo test -p sa_server --test memory_probe -- --ignored --nocapture` (it prints one line per part). It is
//! `#[ignore]`d because it's a measurement, not a check; the one check it does make is that every number is > 0.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicIsize, Ordering};

/// The system allocator, counting every byte it hands out and takes back.
struct Counting;

/// Bytes allocated right now (allocations minus frees).
static LIVE: AtomicIsize = AtomicIsize::new(0);

// SAFETY: every call goes straight to the system allocator with the same layout; the counter is only arithmetic.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        LIVE.fetch_add(layout.size() as isize, Ordering::Relaxed);
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        LIVE.fetch_sub(layout.size() as isize, Ordering::Relaxed);
        unsafe { System.dealloc(ptr, layout) }
    }
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        LIVE.fetch_add(layout.size() as isize, Ordering::Relaxed);
        unsafe { System.alloc_zeroed(layout) }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        LIVE.fetch_add(
            new_size as isize - layout.size() as isize,
            Ordering::Relaxed,
        );
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

/// Bytes allocated right now.
fn live() -> isize {
    LIVE.load(Ordering::Relaxed)
}

/// Build something with `make` and return it with the bytes it holds (live bytes after minus before).
fn measure<T>(make: impl FnOnce() -> T) -> (T, isize) {
    let before = live();
    let value = make();
    (value, live() - before)
}

#[test]
#[ignore]
fn memory_of_a_fresh_spike0_planet() {
    use sa_server::{Server, Support, Tuning};
    use sa_world::{MaterialTable, WorldSize, generate};

    let (world, world_bytes) = measure(|| generate(1, WorldSize::SPIKE0));
    let (sim, sim_bytes) = measure(|| sa_sim::Sim::new(world.size()));
    let tuning = Tuning::default();
    let materials = MaterialTable::builtin();
    let (support, support_bytes) = measure(|| Support::new(&world, &materials, &tuning.support));
    let (client_world, client_bytes) = measure(|| world.clone());
    // The whole server on its own copy of the world: everything it builds at the start (its own sim and support,
    // the physics terrain and the pieces' mask, the outboxes…). WHY the copy is made outside `measure`: the server
    // takes the world it's given, so its bytes are counted once, as `world` above.
    let copy = world.clone();
    let (server, server_bytes) = measure(move || Server::new(copy));
    let rest = server_bytes - sim_bytes - support_bytes;
    let server_total = server_bytes + world_bytes;
    println!("MEMORY world (server copy)        {world_bytes:>12} B");
    println!("MEMORY sim                        {sim_bytes:>12} B");
    println!("MEMORY support                    {support_bytes:>12} B");
    println!("MEMORY physics + rest of server   {rest:>12} B");
    println!("MEMORY server total (world incl.) {server_total:>12} B");
    println!("MEMORY client world               {client_bytes:>12} B");
    println!(
        "MEMORY server + client            {:>12} B",
        server_total + client_bytes
    );
    assert!(world_bytes > 0 && sim_bytes > 0 && support_bytes > 0 && server_bytes > 0);
    drop((world, sim, support, client_world, server));
}

/// What one stored sky chunk costs (bridge K): in a world copy (its 4,096 cells, its slot in the sky's map), and in
/// the server beyond the world (the physics terrain's 64 bits, its collider, the change counters). Ten chunks, each
/// one solid 8 × 8 block, so the per-chunk number isn't lost in rounding.
#[test]
#[ignore]
fn memory_of_a_stored_sky_chunk() {
    use sa_server::Server;
    use sa_world::{Material, WorldSize, generate};
    const N: i64 = 10;
    let world = generate(1, WorldSize::SPIKE0);
    let with_blocks = |w: &mut sa_world::World| {
        for k in 0..N {
            w.fill_block(k * 8 * 2, -150, Material::Stone); // one block, in 10 different chunks
        }
    };
    let mut sky = world.clone();
    let ((), world_bytes) = measure(|| with_blocks(&mut sky));
    let plain = world.clone();
    let (s0, plain_bytes) = measure(move || Server::new(plain));
    let (s1, sky_bytes) = measure(move || Server::new(sky));
    println!(
        "SKY CHUNK world copy             {:>8} B each",
        world_bytes / N as isize
    );
    println!(
        "SKY CHUNK server beyond world    {:>8} B each (physics bits + collider + counters)",
        (sky_bytes - plain_bytes) / N as isize
    );
    assert_eq!(s1.world().sky().len(), N as usize);
    drop((s0, s1));
}

/// Bridge run 3 (L2, L6): what support's band costs on a Spike 0 planet at the default edge of space (made as soon as
/// a sky chunk below the edge is stored: here one stone block 160 px above y = 0, so it's made with the server), how
/// much longer making the server takes because of it, and how long rebuilding it inside a tick takes when the edge
/// moves (the plan: ≈ 3.4 MB, rebuilt in ≤ 60 ms; times in this build's profile).
#[test]
#[ignore]
fn memory_and_time_of_the_support_band() {
    use sa_server::Server;
    use sa_world::{Material, WorldSize, generate};
    use std::time::Instant;
    let world = generate(1, WorldSize::SPIKE0);
    let mut banded = world.clone();
    banded.fill_block(100, -20, Material::Stone); // 160 px above y = 0: below the edge of space
    let started = Instant::now();
    let (mut plain, plain_bytes) = measure(move || Server::new(world));
    let plain_ms = started.elapsed().as_secs_f64() * 1000.0;
    let started = Instant::now();
    let (mut s, band_world_bytes) = measure(move || Server::new(banded));
    let band_ms = started.elapsed().as_secs_f64() * 1000.0;
    let ((), plain_tick) = measure(|| {
        plain.tick();
    });
    let started = Instant::now();
    let ((), band_tick) = measure(|| {
        s.tick();
    });
    let first_tick_ms = started.elapsed().as_secs_f64() * 1000.0;
    let rows = s.support_band_rows();
    s.tuning.space.atmosphere_top_px += 64.0; // the edge slider moves 64 px: the band is built again
    let started = Instant::now();
    s.tick();
    let rebuilt_ms = started.elapsed().as_secs_f64() * 1000.0;
    println!("BAND rows                         {rows:>12}");
    println!(
        "BAND memory (server, band world)  {:>12} B more than without",
        (band_world_bytes + band_tick) - (plain_bytes + plain_tick)
    );
    println!(
        "BAND Server::new                  {band_ms:>12.1} ms (without the band {plain_ms:.1} ms)"
    );
    println!("BAND first tick                   {first_tick_ms:>12.1} ms (nothing built in it)");
    println!(
        "BAND edge moved (rebuilt)         {rebuilt_ms:>12.1} ms, now {} rows",
        s.support_band_rows()
    );
    assert!(rows > 0);
}
