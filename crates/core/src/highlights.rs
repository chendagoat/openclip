//! Decides which stretches of play to keep as highlights, and when to save them. Knows no game,
//! touches no files and never asks for the time, so all of it can be tested at once.

use std::time::{Duration, Instant};

/// Kept before a kill, and after it.
const BEFORE: Duration = Duration::from_secs(5);
const AFTER: Duration = Duration::from_secs(4);

/// How long before its start would be lost a play is saved. A keyframe, the time between two
/// checks and the recorder's own wait take up to 2.6 seconds. The rest is for a clip that is being
/// saved, which takes longer the longer the buffer is. Any more would split plays for nothing.
fn margin(buffer: Duration) -> Duration {
    Duration::from_secs(3) + (buffer / 60).min(Duration::from_secs(2))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Kill {
    pub at: Instant,
    /// As it reads in a title, such as "Mirage".
    pub map: String,
    /// By the game's own name for it, such as "deathmatch".
    pub mode: String,
}

/// Kills close enough to share one highlight, and what to keep of them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Play {
    pub start: Instant,
    pub end: Instant,
    pub kills: usize,
    pub map: String,
    pub mode: String,
}

impl Play {
    fn of(kills: &[Kill]) -> Option<Self> {
        let (first, last) = (kills.first()?, kills.last()?);
        Some(Self {
            // A computer that has only just started may have no time that early.
            start: first.at.checked_sub(BEFORE).unwrap_or(first.at),
            end: last.at + AFTER,
            kills: kills.len(),
            map: first.map.clone(),
            mode: first.mode.clone(),
        })
    }

    pub fn title(&self) -> String {
        let kills = if self.kills == 1 { "1 kill".into() } else { format!("{} kills", self.kills) };
        if self.map.is_empty() {
            kills
        } else {
            format!("{kills} on {}", self.map)
        }
    }
}

/// The kills that haven't been saved yet, oldest first.
#[derive(Debug, Default)]
pub struct Plays {
    kills: Vec<Kill>,
}

impl Plays {
    pub fn add(&mut self, kills: impl IntoIterator<Item = Kill>) {
        self.kills.extend(kills);
    }

    pub fn is_empty(&self) -> bool {
        self.kills.is_empty()
    }

    /// Forgets every kill and says how many there were.
    pub fn clear(&mut self) -> usize {
        std::mem::take(&mut self.kills).len()
    }

    /// When to save, for a recorder that remembers the last `buffer` of play. As late as is safe,
    /// because every save writes all of it, and one can hold several plays.
    pub fn due(&self, buffer: Duration) -> Option<Instant> {
        let first = self.kills.first()?.at;
        Some(first + buffer.saturating_sub(BEFORE + margin(buffer)).max(AFTER))
    }

    /// Takes the plays to cut from a save that was asked for at `asked`: all that can't go on any
    /// more. The oldest is the reason for the save, so one that could is split.
    pub fn take(&mut self, asked: Instant) -> Vec<Play> {
        let mut rest = Vec::new();
        let mut plays = Vec::new();
        for (n, kills) in groups(&std::mem::take(&mut self.kills)).into_iter().enumerate() {
            let over = kills.last().is_some_and(|k| asked >= k.at + BEFORE + AFTER);
            let whole = match (over, n) {
                (true, _) => kills.len(),
                (false, 0) => kills.iter().take_while(|k| asked >= k.at + AFTER).count(),
                (false, _) => 0,
            };
            plays.extend(Play::of(&kills[..whole]));
            rest.extend_from_slice(&kills[whole..]);
        }
        self.kills = rest;
        plays
    }

    /// Gives up the oldest play, and returns how many kills that were. The others may still be in
    /// the recorder's memory.
    pub fn drop_oldest(&mut self) -> usize {
        let count = groups(&self.kills).first().map_or(0, |kills| kills.len());
        self.kills.drain(..count);
        count
    }

    /// Takes everything there is, because recording ends at `asked`. Kills can come in while that
    /// happens, and those weren't recorded.
    pub fn take_all(&mut self, asked: Instant) -> Vec<Play> {
        let mut kills = std::mem::take(&mut self.kills);
        kills.retain(|k| k.at <= asked);
        let plays = groups(&kills).into_iter().filter_map(Play::of);
        plays.map(|p| Play { end: p.end.min(asked), ..p }).collect()
    }
}

/// Puts together the kills whose highlights would overlap.
fn groups(kills: &[Kill]) -> Vec<&[Kill]> {
    kills
        .chunk_by(|a, b| b.at < a.at + AFTER + BEFORE && (&a.map, &a.mode) == (&b.map, &b.mode))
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

    fn kill(at: Instant) -> Kill {
        Kill { at, map: "Mirage".into(), mode: "competitive".into() }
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
                for p in plays.take(asked) {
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
        assert_eq!(saved.iter().map(|p| p.kills).sum::<usize>(), at.len());
        let secs = |t: Instant| (t - zero).as_secs();
        saved.iter().map(|p| (secs(p.start), secs(p.end), p.kills)).collect()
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
        assert_eq!(plays.take(zero + s(300)).len(), 3);
    }

    #[test]
    fn a_younger_play_that_may_go_on_waits() {
        let (zero, mut plays) = (zero(), Plays::default());
        plays.add([10, 28].map(|t| kill(zero + s(t))));
        assert_eq!(plays.take(zero + s(33)).len(), 1);
        assert_eq!(plays.due(s(30)), Some(zero + Duration::from_millis(49_500)));
    }

    #[test]
    fn modes_and_maps_never_mix() {
        let (zero, mut plays) = (zero(), Plays::default());
        let other = |k: Kill| Kill { mode: "deathmatch".into(), ..k };
        plays.add([kill(zero), other(kill(zero + s(2))), other(kill(zero + s(4)))]);
        let all = plays.take(zero + s(20));
        assert_eq!(all.iter().map(|p| p.kills).collect::<Vec<_>>(), [1, 2]);
        assert_eq!(all[1].mode, "deathmatch");
    }

    #[test]
    fn ending_the_recording_saves_what_there_is() {
        let (zero, mut plays) = (zero(), Plays::default());
        plays.add([kill(zero)]);
        let all = plays.take_all(zero + s(2));
        assert_eq!((all.len(), all[0].end), (1, zero + s(2)));
        assert!(plays.is_empty() && plays.due(s(30)).is_none());
    }

    #[test]
    fn kills_after_the_recording_ended_are_left_out() {
        let (zero, mut plays) = (zero(), Plays::default());
        plays.add([0, 11, 30].map(|t| kill(zero + s(t))));
        let all = plays.take_all(zero + s(10));
        assert_eq!(all.iter().map(|p| p.kills).collect::<Vec<_>>(), [1]);
        assert!(plays.is_empty());
    }

    #[test]
    fn a_very_short_buffer_still_waits_for_the_end_of_a_kill() {
        let (zero, mut plays) = (zero(), Plays::default());
        plays.add([kill(zero)]);
        assert_eq!(plays.due(s(5)), Some(zero + s(4)));
    }

    #[test]
    fn titles_say_how_many_and_where() {
        let title = |kills, map: &str| {
            let at = Instant::now();
            Play { start: at, end: at, kills, map: map.into(), mode: String::new() }.title()
        };
        assert_eq!(title(1, "Mirage"), "1 kill on Mirage");
        assert_eq!(title(2, "Dust II"), "2 kills on Dust II");
        assert_eq!(title(3, ""), "3 kills");
    }
}
