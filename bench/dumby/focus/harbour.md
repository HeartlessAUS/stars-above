# Focus: the harbour

scenario: harbour

## What's here
The sea's beach. You start on the sand at x 0. To your LEFT (x negative) a stone quay runs out over the sea (its top
is level with the boat's deck). At the quay's end, about x -150 to x -290, the harbour boat floats, moored: it has a
deck, a cabin with a seat (stand next to it and `board` to get in, `leave` to get out), and holds below. Further left,
about x -420 to x -560, a sealed boat floats in deeper water. Between the boats a planks block floats and a stone block
sank to the bottom. The sea is about 6 px below your feet at the start and gets deep (100-170 px) to the left.

## What to test tonight
- Walk along the quay onto the boat and back; jump on the deck; walk into the cabin and out.
- Jump into the sea from the quay and from the boat; swim up and climb back out.
- Dig at the boat's hull below the waterline (`dig_at` with dy + about 10-30): it should flood, tip bow first and sink.
- Drop blocks (`drop_block`) onto the deck, into the water beside the boats, onto your own head.
- Get into the boat (`board` next to the seat) and try `thrust` and `tilt`, then `leave` on the water.
- Place blocks in the water and on the deck; dig the quay's legs.

## What looks wrong (press report)
- Water standing up in a tower or a wall, or flying through the air; water inside a sealed boat.
- You inside rock, inside the boat's hull, or under the deck; falling through the deck.
- A boat spinning, flying, upside down for no reason, or jumping position; a block that never stops turning.
- You flung far away or moving very fast; you can't move at all.

## Bot weights
- walk 6
- walk_to 5
- jump 4
- dig_at 4
- place_at 2
- mine_back_at 1
- swim 3
- board 3
- leave 1
- thrust 2
- tilt 2
- drop_block 3
- wait 2
- reset 0.3
