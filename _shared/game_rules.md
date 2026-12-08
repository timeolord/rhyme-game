# game rules - how words sit on the grid

- 4/4 only. A bar runs from one downbeat ("the 1") to the next, normally 4 beats. Bars come from the downbeat list, never from counting beats, so a tempo change or one odd bar does not shift the rest of the song.
- One word per bar, and it sits on beat 4. The line you rap during a bar should land on that word on beat 4.
- The screen shows the whole 4 bar block: one row per bar, the scheme letter, beats 1 to 3 as dots, then the word in the beat 4 spot. The playing bar is bright, played bars fade, coming bars are half bright, and the word grows and turns white while beat 4 plays. During the last bar of a block the first word of the next block is previewed underneath.
- Bars come in blocks of 4, and a rhyme scheme gives each bar of the block a letter. Same letter means same rhyme group with a different word, different letters always get different groups, and a new block picks new groups.
- Schemes, cycled with `s`:
  - AABB couplets, the default
  - ABAB alternating
  - AAAA one rhyme for the whole block
  - ABBA enclosed, the outer pair rhymes around an inner couplet
  - XAXA only bars 2 and 4 rhyme, X bars are free with no target word
- Each letter has its own color (a orange, b blue, x gray), so you can see which bars rhyme together. A free bar shows a fourth dot instead of a word.
- Words start at the first full bar at or after `start`; bars before it are intro.
- Within a group only the 12 most common words are used, so prompts stay sayable.

These live in `03_game/src/main.rs`: `SCHEMES`, `BEATS_PER_BAR`, `word_for_bar` and `letter_color`. A new scheme is one more 4 letter string in `SCHEMES`.
