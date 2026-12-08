# game rules - how words sit on the grid

- 4/4 only. A bar runs from one downbeat ("the 1") to the next, normally 4 beats. Bars come from the downbeat list, never from counting beats, so a tempo change or one odd bar does not shift the rest of the song.
- A scheme is a grid of 4 bars by 4 beats. Each cell is empty or a letter, and every letter cell shows a rhyme word on that beat, so a bar can hold several rhymes (internal rhymes) or none. The line you rap should land each word on its beat.
- The screen is a scrolling list of bars: the playing bar sits on a fixed line with one played bar above and 3 coming bars below. Each row has a column per beat: a word where the scheme has a letter, a beat dot where it does not. On every 1 the list glides up one row over a quarter second, so the next block's words are already on screen before you get there. A word grows and turns white while its beat plays.
- Intro bars are rows of four dots with no word, and a countdown under the list says how many intro bars are left, so the first words scroll in from below as the intro ends.
- Bars come in blocks as long as the scheme pattern (4 for the built in ones), and the pattern says which beats of each bar get a letter. Same letter means same rhyme group with a different word, counted in reading order. Different letters always get groups with a different stressed vowel, so b can never rhyme or slant rhyme with a (time and line count as too close). A new block picks new groups.
- The schemes live in [schemes.txt](schemes.txt), one per line with an optional name. Pick one from the dropdown in the top right or cycle with `s`. Make your own with the editor (`e` or the edit button): paint a 4 by 4 grid with A to D, start from any existing scheme, then play it right away or save it to the file under a name.
- Each letter has its own color (a orange, b blue, c green, d pink, e yellow, f violet), so you can see which bars rhyme together.
- Words start at the first full bar at or after `start`; bars before it are intro.
- Within a group only the 12 most common words are used, so prompts stay sayable.

The logic lives in `03_game/src/scheme.rs` (`parse_pattern`, `group_for`, `word_for_cell`, `upsert_line`) and the editor in `03_game/src/ui.rs`. A scheme added to `schemes.txt` by hand is picked up the next time the game starts.
