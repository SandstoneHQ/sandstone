//! What a day and a time zone change while Sandstone is open: at midnight, when the clocks change, and after a flight.

use rune::Tx;

use crate::app::App;

/// How the clock was when somebody last looked.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Seen {
    /// Seconds ahead of UTC, as the system says it.
    zone: i64,
    day: i32,
}

impl Seen {
    pub fn now() -> Seen {
        let zone = crate::store::local_offset();
        Seen { zone, day: crate::when::today(zone) as i32 }
    }
}

/// Every page is drawn again on a new day and in another time zone, and what comes next is worked out again.
pub fn poll(s: &mut App, clock: f64, tx: &mut Tx) -> bool {
    let zone = crate::store::local_offset();
    if zone != s.seen.zone {
        s.offset = zone;
        crate::apps::calendar::outside::moved(s);
    }
    // Days begin and clocks change at a full hour.
    let now = s.wall();
    tx.wake_at(clock + (3600 - (now.at + s.offset).rem_euclid(3600)) as f64 + 0.1);
    let new = Seen { zone, day: now.day() };
    if new == s.seen { return false }
    s.seen = new;
    crate::remind::again(s, clock);
    crate::plug::new_day(s);
    true
}
