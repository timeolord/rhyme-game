# game rules - how words sit on the grid

- 4/4 only. A bar is 4 beats starting on the downbeat ("the 1").
- One word per bar. The line you rap during a bar should end on that word, ideally landing on beat 4 or the next 1.
- 4 bars in a row share a rhyme group, then the group changes.
- Words start at the first full bar at or after `start`; bars before it are intro.
- Within a group only the 12 most common words are used, so prompts stay sayable.

These constants live at the top of `03_game/src/main.rs` (`BEATS_PER_BAR`, `BARS_PER_GROUP`) and in `word_for_bar`.
