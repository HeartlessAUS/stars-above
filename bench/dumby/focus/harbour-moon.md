# Focus: the harbour on the Moon (0.16 g)

scenario: harbour
gravity: 0.16

The same harbour as `harbour.md` (read it: the quay, the moored boat, the sealed boat, the planks block, the sunk
stone block, the sea), played at the Moon's gravity. The window keeps 0.16 g after every reset (`--gravity`).

## What's here
The sea's beach. You start on the sand at x 0. To your LEFT (x negative) a stone quay runs out over the sea (its top
is level with the boat's deck). At the quay's end, about x -150 to x -290, the harbour boat floats, moored: it has a
deck, a cabin with a seat, and holds below. Walking onto the deck already puts you aboard (the view says "aboard: ship
1"); `board` only takes the seat, when you stand next to it and the view says "can board: ship 1" (`leave` gets out). Further left,
about x -420 to x -560, a sealed boat floats in deeper water. Between the boats a planks block floats and a stone block
sank to the bottom. The sea is about 6 px below your feet at the start and gets deep (100-170 px) to the left.

## What to test tonight
- Jump high (the Moon lets you jump about six times as high): onto the cabin roof, over the boat, into the sea.
- Jump into the sea from the quay and from the boat; swim up and climb back out.
- Sink the boat: `dig_hull` (stand on its deck or the quay next to it) digs its hull under the water: it floods slower
  than on Earth (about 0.4 times as fast) and sinks slowly, bow first.
- Drop blocks (`drop_block`) onto the deck and into the water beside the boats: they fall slowly and should splash.
- Get into the boat (`board` next to the seat) and try `thrust` and `tilt`, then `leave` on the water.
- Place blocks in the water and on the deck; dig the quay's legs.

## What's normal on the Moon (don't report)
- Everything falls slowly and you jump very high; you take a long time to come down.
- A boat or a block dropped into the water sinks in slowly (deepest after about 1 s) and comes back up slowly; it
  may bob only once or twice (already known).
- Ripples roll slowly; splash drops fly high and take a long time to land.
- A boat floats at the SAME level as on Earth (about 62% under water). Gravity doesn't change how high it floats.

## What looks wrong (press report)
- Water standing up in a tower or a wall, or flying through the air for a very long time; water inside a sealed boat.
- A block or boat that drops into the water and stops dead without bobbing, or never stops bobbing.
- A boat floating much higher or lower than about 62% under (riding on top of the water, or awash).
- No splash at all when a block or you land in the water from high up.
- You inside rock, inside the boat's hull, or under the deck; falling through the deck.
- A boat spinning, flying, upside down for no reason, or jumping position; a block that never stops turning.
- You flung far away or moving very fast; you can't move at all.

## Bot weights
- walk 6
- walk_to 5
- jump 5
- dig_at 4
- dig_hull 3
- place_at 2
- mine_back_at 1
- swim 3
- board 3
- leave 1
- thrust 2
- tilt 2
- drop_block 4
- wait 2
- reset 0.3
