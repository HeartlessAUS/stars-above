# Focus: the harbour on a heavy world (2.5 g)

scenario: harbour
gravity: 2.5

The same harbour as `harbour.md` (read it: the quay, the moored boat, the sealed boat, the planks block, the sunk
stone block, the sea), played at 2.5 times Earth's gravity. The window keeps 2.5 g after every reset (`--gravity`).

## What's here
The sea's beach. You start on the sand at x 0. To your LEFT (x negative) a stone quay runs out over the sea (its top
is level with the boat's deck). At the quay's end, about x -150 to x -290, the harbour boat floats, moored: it has a
deck, a cabin with a seat, and holds below. Walking onto the deck already puts you aboard (the view says "aboard: ship
1"); `board` only takes the seat, when you stand next to it and the view says "can board: ship 1" (`leave` gets out). Further left,
about x -420 to x -560, a sealed boat floats in deeper water. Between the boats a planks block floats and a stone block
sank to the bottom. The sea is about 6 px below your feet at the start and gets deep (100-170 px) to the left.

## What to test tonight
- Walk along the quay onto the boat and back; jump on the deck (jumps are low here); walk into the cabin and out.
- Jump into the sea from the quay and from the boat; swim up and climb back out.
- Sink the boat: `dig_hull` (stand on its deck or the quay next to it) digs its hull under the water: it floods fast
  (about 1.6 times
  Earth's speed) and should tip bow first and sink.
- Drop blocks (`drop_block`) onto the deck, into the water beside the boats, onto your own head: they hit hard.
- Get into the boat (`board` next to the seat) and try `thrust` and `tilt` (the boat is heavy: thrust lifts less),
  then `leave` on the water.
- Place blocks in the water and on the deck; dig the quay's legs.

## What's normal on a heavy world (don't report)
- Everything falls fast; your jumps are low; you land hard.
- A boat or a block dropped into the water bobs quickly with short bobs (about 0.7 s each) and settles soon.
- Ripples roll fast; splash drops fall back quickly.
- A boat floats at the SAME level as on Earth (about 62% under water). Gravity doesn't change how high it floats
  (the water weighs more too), unless F5's "boats and gravity" is set to arcade.

## What looks wrong (press report)
- Water standing up in a tower or a wall, or flying through the air; water inside a sealed boat.
- A boat sinking with no hole in it, or floating much lower or higher than about 62% under.
- No splash at all when a block or you land in the water from high up.
- You inside rock, inside the boat's hull, or under the deck; falling through the deck (a heavy landing is the test).
- A boat spinning, flying, upside down for no reason, or jumping position; a block that never stops turning.
- You flung far away or moving very fast; you can't move at all.

## Bot weights
- walk 6
- walk_to 5
- jump 4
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
