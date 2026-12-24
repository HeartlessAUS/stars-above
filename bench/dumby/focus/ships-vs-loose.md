# Focus: ships against loose things (water, sand, crumbs, blocks)

scenario: ship-hold-bodies

Idea I-0161 ("ships vs loose stuff"). The same layouts as the I-0161 test scripts: to play another of them, copy this
file and change the `scenario:` line to `ship-drops`, `ship-flood-fly`, `ship-ram-water`, `ship-ram-grains` or
`ship-ram-debris` (each scenario file's header draws its layout).

## What's here
A flat stone pad under a tall clear sky. You start at x 0. About 48 px to your RIGHT stands the tiny ship (56 px wide,
40 tall): a cockpit with the seat on its left, a hold on its right. In the hold lie two loose blocks: a planks crate
and a stone chunk. Walk right until you touch the hull; the view says "can board: ship 1" and `board` takes the seat.
Riding, `thrust` fires the engine under the floor and `tilt left|right` turns the ship. `leave` gets you out (in the
air you fall). Nothing on this pad is water or sea: water you place stays on the pad as a puddle.

## What to test tonight
- Board, `thrust` up for 60-120 ticks, `tilt` hard both ways, let go and fall; land rough on the pad.
- Turn the ship upside down in the air (`tilt` for a long time) and let it land on its roof.
- Before flying: dig the ship's roof or floor (`dig_at` at the hull, about dx +60..+100 from the start, the roof
  about 40 px up): a hole in the hold's floor should let the crate and chunk fall out once it's in the air; a hole in
  the roof lets things in.
- Place sand and water on the ship's roof and next to it (`place_at` with `sand` or `water`), then fly away from it.
- Drop blocks (`drop_block`) onto the ship, in front of it and on your own head; fly into blocks lying on the pad.
- Leave the ship in mid-air and land on its roof.

## What's normal here (don't report)
- The ship tips towards the side its cargo or water sits on while you thrust: correct, the weight is off-centre.
- Under thrust the crate stays pressed to the hold's floor; it slides about only when the engine is off.
- Water poured on the roof runs off the sides onto the pad.
- A block that comes to rest on the pad settles into the ground (it stops being a separate body).
- Known and already tested (I-0161 run 1, don't report again): water or sand dropped into a roof hole doesn't go in
  and piles on the hole; a crate falling out of a holed floor is put back in the hold; sand or crumbs on the ship's
  roof can pin it to the pad; the ship bounces off a heap of sand or crumbs, or a resting block, as off a wall.

## What looks wrong (press report)
- The crate or chunk outside the ship while the hull is whole, or stuck inside the hull's wall.
- Water appearing inside the hold or cockpit without a hole, or water vanishing.
- The ship sinking into the pad, falling through it, or spinning on the spot for no reason.
- You inside the hull, inside rock or sand, or flung far away or very fast; you can't move at all.
- Sand or water standing in a tower in the air, or hanging in mid-air.

## Bot weights
- walk 4
- walk_to 3
- jump 3
- dig_at 4
- place_at 4
- mine_back_at 0.5
- board 4
- leave 2
- thrust 5
- tilt 4
- drop_block 3
- wait 2
- reset 0.3
