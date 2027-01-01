//! Decides which stretches of play to keep as highlights, and when to save them. Knows no game,
//! touches no files and never asks for the time, so all of it can be tested at once.

use crate::games::Game;
use std::time::{Duration, Instant};

/// The least that is kept before and after a moment, however short the buffer is.
const BEFORE: Duration = Duration::from_secs(5);
pub(crate) const AFTER: Duration = Duration::from_secs(4);

/// How long before its start would be lost a play is saved. A keyframe, the time between two
/// checks and the recorder's own wait take up to 2.6 seconds. The rest is for a clip that is being
/// saved, which takes longer the longer the buffer is. Any more would split plays for nothing.
fn margin(buffer: Duration) -> Duration {
    Duration::from_secs(3) + (buffer / 60).min(Duration::from_secs(2))
}

/// How much to keep around a moment, if the recorder remembers enough.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Around {
    pub before: Duration,
    pub after: Duration,
}

impl Around {
    /// What fits into a recorder that remembers the last `buffer`, with time left to save it. What
    /// came before gives way first.
    fn fit(self, buffer: Duration) -> Self {
        let room = buffer.saturating_sub(margin(buffer));
        let after = self.after.min(room.saturating_sub(BEFORE)).max(AFTER);
        let before = self.before.min(room.saturating_sub(after)).max(BEFORE);
        Self { before, after }
    }
}

/// Something in a game that is worth keeping.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Moment {
    pub at: Instant,
    pub game: Game,
    pub what: What,
    /// The map or level as it reads in a title, such as "Mirage".
    pub place: String,
    /// The player is asked before it is kept for good, as after a Deathmatch.
    pub ask: bool,
    pub around: Around,
    /// How many have to share a highlight for it to be kept.
    pub at_least: usize,
}

impl Moment {
    fn before(&self, buffer: Duration) -> Duration {
        self.around.fit(buffer).before
    }

    fn after(&self, buffer: Duration) -> Duration {
        self.around.fit(buffer).after
    }

    /// When nothing that happens can join its highlight any more.
    fn over(&self, buffer: Duration) -> Instant {
        self.at + self.before(buffer) + self.after(buffer)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum What {
    Kill,
    /// A new best in a level, in percent.
    Best(u32),
    Complete,
}

/// Moments close enough to share one highlight, and what to keep of them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Play {
    pub start: Instant,
    pub end: Instant,
    pub game: Game,
    pub what: Vec<What>,
    pub place: String,
    pub ask: bool,
}

impl Play {
    fn of(moments: &[Moment], buffer: Duration) -> Option<Self> {
        let (first, last) = (moments.first()?, moments.last()?);
        Some(Self {
            // A computer that has only just started may have no time that early.
            start: first.at.checked_sub(first.before(buffer)).unwrap_or(first.at),
            end: last.at + last.after(buffer),
            game: first.game,
            what: moments.iter().map(|m| m.what).collect(),
            place: first.place.clone(),
            ask: first.ask,
        })
    }

    pub fn title(&self) -> String {
        let place = &self.place;
        let on = |what: String| if place.is_empty() { what } else { format!("{what} on {place}") };
        if self.what.contains(&What::Complete) {
            let level = if place.is_empty() { "a level" } else { place };
            return format!("Completed {level}");
        }
        let best = self.what.iter().filter_map(|what| match what {
            What::Best(percent) => Some(percent),
            _ => None,
        });
        match (best.max(), self.what.len()) {
            (Some(percent), _) => on(format!("{percent}%")),
            (None, 1) => on("1 kill".into()),
            (None, kills) => on(format!("{kills} kills")),
        }
    }
}

/// The moments that haven't been saved yet, oldest first.
#[derive(Debug, Default)]
pub struct Plays {
    moments: Vec<Moment>,
    /// The last moment that was taken from a play that could still go on, and until when.
    unfinished: Option<(Moment, Instant)>,
}

impl Plays {
    pub fn add(&mut self, moments: impl IntoIterator<Item = Moment>) {
        let unfinished = &self.unfinished;
        self.moments.extend(moments.into_iter().map(|m| match unfinished {
            // The play it belongs to was long enough, and only saved early.
            Some((last, until)) if is_same(last, &m) && m.at < *until => {
                Moment { at_least: 1, ..m }
            }
            _ => m,
        }));
    }

    pub fn is_empty(&self) -> bool {
        self.moments.is_empty()
    }

    /// Forgets every moment and says how many there were.
    pub fn clear(&mut self) -> usize {
        std::mem::take(&mut self.moments).len()
    }

    /// Forgets what can no longer become a highlight, because too little happened in a row. Nothing
    /// has to be saved for it then.
    pub fn forget_short(&mut self, now: Instant, buffer: Duration) {
        self.retain(buffer, |play| {
            is_enough(play) || play.last().is_some_and(|m| now < m.over(buffer))
        });
    }

    /// The same when recording ends, and nothing can follow.
    pub fn forget_all_short(&mut self, buffer: Duration) {
        self.retain(buffer, is_enough);
    }

    fn retain(&mut self, buffer: Duration, keep: impl Fn(&[Moment]) -> bool) {
        // Nearly always. The moments needn't be copied then.
        if groups(&self.moments, buffer).into_iter().all(&keep) {
            return;
        }
        let kept: Vec<_> = groups(&self.moments, buffer).into_iter().filter(|p| keep(p)).collect();
        self.moments = kept.concat();
    }

    /// When to save, for a recorder that remembers the last `buffer` of play. As late as is safe,
    /// because every save writes all of it, and one can hold several plays.
    pub fn due(&self, buffer: Duration) -> Option<Instant> {
        groups(&self.moments, buffer).into_iter().filter_map(|play| due(play, buffer)).min()
    }

    /// Takes the plays to cut from a save that was asked for at `asked`: all that can't go on any
    /// more. One that could is split if it was due, or if it's the oldest.
    pub fn take(&mut self, asked: Instant, buffer: Duration) -> Vec<Play> {
        let mut rest = Vec::new();
        let mut plays = Vec::new();
        let all = std::mem::take(&mut self.moments);
        for (n, play) in groups(&all, buffer).into_iter().enumerate() {
            let over = play.last().is_some_and(|m| asked >= m.over(buffer));
            if !is_enough(play) {
                if !over {
                    rest.extend_from_slice(play);
                }
                continue;
            }
            let urgent = n == 0 || due(play, buffer).is_some_and(|due| asked >= due);
            let whole = match (over, urgent) {
                (true, _) => play.len(),
                (false, true) => {
                    play.iter().take_while(|m| asked >= m.at + m.after(buffer)).count()
                }
                (false, false) => 0,
            };
            if let (false, Some(last)) = (over, play[..whole].last()) {
                self.unfinished = Some((last.clone(), last.over(buffer)));
            }
            plays.extend(Play::of(&play[..whole], buffer));
            // What is left belongs to a play that was long enough.
            let left = play[whole..].iter().cloned();
            rest.extend(left.map(|m| if whole > 0 { Moment { at_least: 1, ..m } } else { m }));
        }
        self.moments = rest;
        plays
    }

    /// Gives up the oldest play, and returns how many moments that were. The others may still be in
    /// the recorder's memory.
    pub fn drop_oldest(&mut self, buffer: Duration) -> usize {
        let count = groups(&self.moments, buffer).first().map_or(0, |play| play.len());
        self.moments.drain(..count);
        count
    }

    /// Takes everything there is, because recording ends at `asked`. Moments can come in while that
    /// happens, and those weren't recorded.
    pub fn take_all(&mut self, asked: Instant, buffer: Duration) -> Vec<Play> {
        let mut moments = std::mem::take(&mut self.moments);
        moments.retain(|m| m.at <= asked);
        let plays = groups(&moments, buffer)
            .into_iter()
            .filter(|play| is_enough(play))
            .filter_map(|play| Play::of(play, buffer));
        plays.map(|p| Play { end: p.end.min(asked), ..p }).collect()
    }
}

/// Whether so much happened in this play that it's kept.
fn is_enough(play: &[Moment]) -> bool {
    play.first().is_some_and(|m| play.len() >= m.at_least)
}

/// When a play has to be saved, if it's one to keep. Its first moment decides. But the one that made
/// it worth keeping has to be over, even if the start of a long play is lost by then.
fn due(play: &[Moment], buffer: Duration) -> Option<Instant> {
    let first = play.first().filter(|_| is_enough(play))?;
    let decisive = &play[first.at_least.saturating_sub(1)];
    let wait = buffer.saturating_sub(first.before(buffer) + margin(buffer));
    Some((first.at + wait).max(decisive.at + decisive.after(buffer)))
}

/// Whether two moments may share a highlight.
fn is_same(a: &Moment, b: &Moment) -> bool {
    (a.game, &a.place, a.ask) == (b.game, &b.place, b.ask)
}

/// Puts together the moments whose highlights would overlap.
fn groups(moments: &[Moment], buffer: Duration) -> Vec<&[Moment]> {
    moments
        .chunk_by(|a, b| is_same(a, b) && b.at < a.at + a.after(buffer) + b.before(buffer))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn s(seconds: u64) -> Duration {
        Duration::from_secs(seconds)
    }

    /// Far enough from the computer's start that earlier times exist.
    fn zero() -> Instant {
        Instant::now() + s(1_000)
    }

    const BEFORE: Duration = s(5);

    fn kill(at: Instant) -> Moment {
        let around = Around { before: super::BEFORE, after: AFTER };
        let place = "Mirage".into();
        Moment { at, game: Game::Cs2, what: What::Kill, place, ask: false, around, at_least: 1 }
    }

    /// Plays through kills at these seconds the way the recorder would, looking twice a second,
    /// and returns what was saved as seconds: start, end, kills.
    fn saved(buffer: u64, at: &[u64]) -> Vec<(u64, u64, usize)> {
        let (zero, mut plays, mut saved) = (zero(), Plays::default(), Vec::new());
        for half in 0..2_000 {
            let now = zero + Duration::from_millis(half * 500);
            plays.add(at.iter().map(|&t| zero + s(t)).filter(|&t| t == now).map(kill));
            if plays.due(s(buffer)).is_some_and(|due| now >= due) {
                // The recorder may wait a second before it saves, and needs a keyframe.
                let asked = now + Duration::from_millis(1_050);
                let oldest = asked - s(buffer) + s(1);
                for p in plays.take(asked, s(buffer)) {
                    assert!(p.start >= oldest, "the start of a play was lost");
                    assert!(p.end <= asked, "a play was cut before its end");
                    saved.push(p);
                }
            }
        }
        assert!(plays.is_empty());
        for &t in at {
            let t = zero + s(t);
            assert!(saved.iter().any(|p| p.start + BEFORE <= t && t + AFTER <= p.end));
        }
        assert_eq!(saved.iter().map(|p| p.what.len()).sum::<usize>(), at.len());
        let secs = |t: Instant| (t - zero).as_secs();
        saved.iter().map(|p| (secs(p.start), secs(p.end), p.what.len())).collect()
    }

    #[test]
    fn one_kill_is_saved_with_what_is_around_it() {
        for buffer in [15, 30, 300] {
            assert_eq!(saved(buffer, &[10]), [(5, 14, 1)]);
        }
    }

    #[test]
    fn kills_close_together_share_a_highlight() {
        assert_eq!(saved(30, &[10, 13, 18]), [(5, 22, 3)]);
        assert_eq!(saved(30, &[10, 30]), [(5, 14, 1), (25, 34, 1)]);
        // With the shortest buffer too.
        assert_eq!(saved(15, &[10, 12]), [(5, 16, 2)]);
        // Two at the same moment.
        assert_eq!(saved(30, &[10, 10]), [(5, 14, 2)]);
    }

    #[test]
    fn a_play_longer_than_the_buffer_is_split() {
        let kills: Vec<u64> = (2..=12).map(|n| n * 5).collect();
        for buffer in [15, 30] {
            assert!(saved(buffer, &kills).len() > 1);
        }
        assert_eq!(saved(300, &kills), [(5, 64, 11)]);
    }

    #[test]
    fn one_save_holds_several_plays() {
        let (zero, mut plays) = (zero(), Plays::default());
        plays.add([10, 40, 80].map(|t| kill(zero + s(t))));
        // 290 seconds after the first kill.
        assert_eq!(plays.due(s(300)), Some(zero + s(300)));
        assert_eq!(plays.take(zero + s(300), s(300)).len(), 3);
    }

    #[test]
    fn a_younger_play_that_may_go_on_waits() {
        let (zero, mut plays) = (zero(), Plays::default());
        plays.add([10, 28].map(|t| kill(zero + s(t))));
        assert_eq!(plays.take(zero + s(33), s(30)).len(), 1);
        assert_eq!(plays.due(s(30)), Some(zero + Duration::from_millis(49_500)));
    }

    #[test]
    fn modes_and_maps_never_mix() {
        let (zero, mut plays) = (zero(), Plays::default());
        let other = |m: Moment| Moment { ask: true, ..m };
        plays.add([kill(zero), other(kill(zero + s(2))), other(kill(zero + s(4)))]);
        let all = plays.take(zero + s(20), s(30));
        assert_eq!(all.iter().map(|p| p.what.len()).collect::<Vec<_>>(), [1, 2]);
        assert!(!all[0].ask && all[1].ask);
    }

    #[test]
    fn ending_the_recording_saves_what_there_is() {
        let (zero, mut plays) = (zero(), Plays::default());
        plays.add([kill(zero)]);
        let all = plays.take_all(zero + s(2), s(30));
        assert_eq!((all.len(), all[0].end), (1, zero + s(2)));
        assert!(plays.is_empty() && plays.due(s(30)).is_none());
    }

    #[test]
    fn kills_after_the_recording_ended_are_left_out() {
        let (zero, mut plays) = (zero(), Plays::default());
        plays.add([0, 11, 30].map(|t| kill(zero + s(t))));
        let all = plays.take_all(zero + s(10), s(30));
        assert_eq!(all.iter().map(|p| p.what.len()).collect::<Vec<_>>(), [1]);
        assert!(plays.is_empty());
    }

    /// Like [`saved`], for kills that only count if at least `at_least` come in a row. A long play may
    /// lose its start.
    fn saved_in_a_row(buffer: u64, at_least: usize, at: &[u64]) -> Vec<(u64, u64, usize)> {
        let (zero, mut plays, mut saved) = (zero(), Plays::default(), Vec::new());
        for half in 0..400 {
            let now = zero + Duration::from_millis(half * 500);
            let new = at.iter().map(|&t| zero + s(t)).filter(|&t| t == now);
            plays.add(new.map(|t| Moment { at_least, ..kill(t) }));
            plays.forget_short(now, s(buffer));
            if plays.due(s(buffer)).is_some_and(|due| now >= due) {
                let asked = now + Duration::from_millis(1_050);
                let taken = plays.take(asked, s(buffer));
                assert!(!taken.is_empty(), "the recorder saved for nothing");
                saved.extend(taken);
            }
        }
        assert!(plays.is_empty());
        let secs = |t: Instant| (t - zero).as_secs();
        saved.iter().map(|p| (secs(p.start), secs(p.end), p.what.len())).collect()
    }

    #[test]
    fn with_a_minimum_only_enough_kills_in_a_row_are_saved() {
        // Alone, two in a row, and three in a row.
        let kills = [10, 40, 44, 80, 86, 90];
        assert_eq!(saved_in_a_row(30, 1, &kills), [(5, 14, 1), (35, 48, 2), (75, 94, 3)]);
        assert_eq!(saved_in_a_row(30, 2, &kills), [(35, 48, 2), (75, 94, 3)]);
        assert_eq!(saved_in_a_row(30, 3, &kills), [(75, 94, 3)]);
        assert_eq!(saved_in_a_row(30, 4, &kills), []);
        // The third comes when the first should long have been saved.
        for buffer in [15, 30] {
            assert_eq!(saved_in_a_row(buffer, 3, &[10, 18, 26]), [(5, 30, 3)]);
        }
        // What follows a play that was long enough belongs to it.
        let long = saved_in_a_row(30, 2, &[10, 18, 26, 34]);
        assert_eq!(long.iter().map(|p| p.2).sum::<usize>(), 4);
    }

    #[test]
    fn when_recording_ends_too_few_kills_are_not_saved() {
        let (zero, mut plays) = (zero(), Plays::default());
        plays.add([0, 30, 34].map(|t| Moment { at_least: 2, ..kill(zero + s(t)) }));
        let taken = plays.take_all(zero + s(40), s(60));
        assert_eq!(taken.iter().map(|p| p.what.len()).collect::<Vec<_>>(), [2]);
        plays.add([Moment { at_least: 2, ..kill(zero) }]);
        plays.forget_all_short(s(60));
        assert!(plays.is_empty());
    }

    #[test]
    fn as_much_around_a_kill_as_the_buffer_allows() {
        let wish = Around { before: s(15), after: s(10) };
        let fit = |buffer| wish.fit(s(buffer));
        assert_eq!(fit(30), Around { before: s(15), after: s(10) });
        assert_eq!(fit(15), Around { before: s(5), after: Duration::from_millis(6_750) });
        assert_eq!(fit(5), Around { before: s(5), after: s(4) });
        for buffer in 15..=600 {
            let (buffer, fit, zero) = (s(buffer), fit(buffer), zero());
            assert!(fit.before + fit.after + margin(buffer) <= buffer);
            let mut plays = Plays::default();
            plays.add([Moment { around: wish, ..kill(zero) }]);
            let asked = plays.due(buffer).unwrap() + Duration::from_millis(1_550);
            let play = plays.take(asked, buffer).remove(0);
            assert_eq!((play.start, play.end), (zero - fit.before, zero + fit.after));
            assert!(play.start >= asked - buffer + s(1));
        }
    }

    #[test]
    fn with_two_games_open_neither_waits_too_long() {
        let (zero, mut plays) = (zero(), Plays::default());
        let level = Moment {
            game: Game::GeometryDash,
            what: What::Complete,
            around: Around { before: s(15), after: AFTER },
            ..kill(zero + s(5))
        };
        plays.add([kill(zero), level, kill(zero + s(12))]);
        // The level needs 15 seconds from before it, so it can't wait as long as the kills.
        let asked = plays.due(s(30)).unwrap();
        assert_eq!(asked, zero + Duration::from_millis(16_500));
        let taken = plays.take(asked, s(30));
        assert_eq!(
            taken.iter().map(|p| p.game).collect::<Vec<_>>(),
            [Game::Cs2, Game::GeometryDash]
        );
        assert!(taken[1].start > asked - s(30));
        assert!(plays.due(s(30)).unwrap() > asked);
    }

    #[test]
    fn a_very_short_buffer_still_waits_for_the_end_of_a_kill() {
        let (zero, mut plays) = (zero(), Plays::default());
        plays.add([kill(zero)]);
        assert_eq!(plays.due(s(5)), Some(zero + s(4)));
    }

    #[test]
    fn titles_say_how_many_and_where() {
        use What::*;
        let title = |what: &[What], place: &str| {
            let (at, what, place) = (Instant::now(), what.to_vec(), place.to_owned());
            Play { start: at, end: at, game: Game::Cs2, what, place, ask: false }.title()
        };
        assert_eq!(title(&[Kill], "Mirage"), "1 kill on Mirage");
        assert_eq!(title(&[Kill, Kill], "Dust II"), "2 kills on Dust II");
        assert_eq!(title(&[Kill; 3], ""), "3 kills");
        assert_eq!(title(&[Best(71), Best(98)], "Bloodbath"), "98% on Bloodbath");
        assert_eq!(title(&[Best(98), Complete], "Bloodbath"), "Completed Bloodbath");
        assert_eq!(title(&[Complete], ""), "Completed a level");
    }

    #[test]
    fn a_level_is_saved_with_more_of_the_way_there() {
        for (buffer, before) in [(5, 5), (15, 7), (30, 15), (300, 15)] {
            let (buffer, zero, mut plays) = (s(buffer), zero(), Plays::default());
            let around = Around { before: s(15), after: AFTER };
            let kept = around.fit(buffer).before;
            assert_eq!(kept.as_secs(), before);
            plays.add([Moment {
                game: Game::GeometryDash,
                what: What::Complete,
                around,
                ..kill(zero)
            }]);
            let asked = plays.due(buffer).unwrap() + Duration::from_millis(1_550);
            let play = plays.take(asked, buffer).remove(0);
            assert_eq!((play.start, play.end), (zero - kept, zero + AFTER));
            // The shortest buffers can't hold all of it, which is so for kills too.
            assert!(buffer < s(15) || play.start >= asked - buffer + s(1));
        }
    }
}
