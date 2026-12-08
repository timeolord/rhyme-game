# game rules - how words sit on the grid

- 4/4 only. A bar runs from one downbeat ("the 1") to the next, normally 4 beats. Bars come from the downbeat list, never from counting beats, so a tempo change or one odd bar does not shift the rest of the song.
- One word per bar, and it sits on beat 4. The line you rap during a bar should land on that word on beat 4.
- The screen is a scrolling list of bars: the playing bar sits on a fixed line with one played bar above and 3 coming bars below. Each row is the scheme letter, beats 1 to 3 as dots, then the word in the beat 4 spot. On every 1 the list glides up one row over a quarter second, so the next block's words are already on screen before you get there. The word grows and turns white while beat 4 plays.
- Intro bars are rows of four dots with no word, and a countdown under the list says how many intro bars are left, so the first words scroll in from below as the intro ends.
- Bars come in blocks as long as the scheme pattern (4 for the built in ones), and the pattern gives each bar of the block a letter. Same letter means same rhyme group with a different word. Different letters always get groups with a different stressed vowel, so b can never rhyme or slant rhyme with a (time and line count as too close). A new block picks new groups.
- The schemes live in [schemes.txt](schemes.txt), one per line with an optional name. Pick one from the dropdown in the top right or cycle with `s`. A pattern can be any length; its length is how many bars a block lasts.
- Each letter has its own color (a orange, b blue, c green, d pink, e yellow, f violet, x gray), so you can see which bars rhyme together. A free bar shows a fourth dot instead of a word.
- Words start at the first full bar at or after `start`; bars before it are intro.
- Within a group only the 12 most common words are used, so prompts stay sayable.

The logic lives in `03_game/src/main.rs`: `parse_schemes`, `group_for`, `word_for_bar` and `letter_color`. A new scheme is one more line in `schemes.txt`, picked up the next time the game starts.
