# game rules - how words sit on the grid

- 4/4 only. A bar runs from one downbeat ("the 1") to the next, normally 4 beats. Bars come from the downbeat list, never from counting beats, so a tempo change or one odd bar does not shift the rest of the song.
- One word per bar, and it sits on beat 4. The line you rap during a bar should land on that word on beat 4.
- The screen is a scrolling list of bars: the playing bar sits on a fixed line with one played bar above and 3 coming bars below. Each row is the scheme letter, beats 1 to 3 as dots, then the word in the beat 4 spot. On every 1 the list glides up one row over a quarter second, so the next block's words are already on screen before you get there. The word grows and turns white while beat 4 plays.
- Intro bars are rows of four dots with no word, and a countdown under the list says how many intro bars are left, so the first words scroll in from below as the intro ends.
- Bars come in blocks of 4, and a rhyme scheme gives each bar of the block a letter. Same letter means same rhyme group with a different word. Different letters always get groups with a different stressed vowel, so b can never rhyme or slant rhyme with a (time and line count as too close). A new block picks new groups.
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
