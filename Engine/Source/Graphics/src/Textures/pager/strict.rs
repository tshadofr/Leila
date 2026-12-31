use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::{Duration, Instant};

use super::relief::{Card, SLACK};

const MIB: u64 = 1 << 20;
const STEP: u64 = 64 * MIB;
const BURST: [u64; 2] = [128 * MIB, 512 * MIB];
const FRAME_GEN: u64 = 480 * MIB;
const FRAME_GEN_MADE: Duration = Duration::from_secs(10);
const FRAME_GEN_MOST: Duration = Duration::from_secs(180);

const FLOOR: u64 = 2400 * MIB;
const EVERY: Duration = Duration::from_millis(250);
const GAP: Duration = Duration::from_secs(5);
const OVER_HOLD: Duration = Duration::from_secs(2);
const PACE: Duration = Duration::from_secs(2);
const ASK: [u64; 2] = [64 * MIB, 256 * MIB];
const UP_AFTER: Duration = Duration::from_secs(2);
const UP_AFTER_ASK: Duration = Duration::from_secs(10);
const UP_LEAST: u64 = 128 * MIB;
const FOLLOWS: Duration = Duration::from_secs(2);
const REFUSED_HOLD: Duration = Duration::from_secs(2);
const REFUSED_GAP: Duration = Duration::from_secs(1);
const BRIM: u64 = 128 * MIB;
const _: () = assert!(BRIM <= BURST[0]);
const STORM: u64 = 1000;
const STORM_HOLD: Duration = Duration::from_secs(2);
const OPEN: Duration = Duration::from_secs(60);
const MOST_OPENS: u32 = 4;
const SHED_WITHIN: Duration = Duration::from_secs(30);
const KEPT_FOR: Duration = Duration::from_secs(600);
const BLIND: Duration = Duration::from_secs(5);
const SAY_EVERY: Duration = Duration::from_secs(60);

fn since(now: Instant, then: Instant) -> Duration {
    now.saturating_duration_since(then)
}

fn line(card: &Card, owed: u64) -> u64 {
    let burst = (card.budget / 32).clamp(BURST[0], BURST[1]);
    card.target.saturating_sub(burst).saturating_sub(owed.min(card.budget / 12))
}

fn fits(pool: u64, filled: u64, line: u64) -> u64 {
    pool.saturating_add(line.saturating_sub(filled)).saturating_sub(filled.saturating_sub(line))
}

pub(super) fn categories(goal: u64, asked: u64, own: u64) -> u64 {
    if goal >= own || own == 0 {
        return asked;
    }
    let launch = (u128::from(goal) * u128::from(asked) / u128::from(own)) as u64;
    launch.min(goal / 10 * 9) & !0xFFFF
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Why {
    Held,
    Asked,
    Room,
    Storm,
    Kept,
    Blind,
}

#[derive(Clone, Copy, Debug)]
struct Look {
    card: Option<Card>,
    pool: u64,
    refusals: u64,
    starved: bool,
    waiting: bool,
    generate: [bool; 2],
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Tally {
    held: u32,
    asked: u32,
    asked_bytes: u64,
    opened: u32,
    refused: u64,
    looks: u32,
    full: u32,
    past_line: u32,
    past_target: u32,
}

#[derive(Debug)]
struct Strict {
    own: u64,
    floor: u64,
    goal: u64,
    looked: Option<Instant>,
    changed: Option<(Instant, Why)>,
    over: Option<Instant>,
    least: Option<(Instant, u64, u64)>,
    shed: Option<(Instant, u64)>,
    kept: Option<(Instant, u64)>,
    refused: Option<(Instant, Instant)>,
    brim: bool,
    storm: Option<Instant>,
    open: Option<Instant>,
    opens: u32,
    blind: Option<Instant>,
    generate: [Option<Instant>; 2],
    tally: Tally,
}

impl Strict {
    fn new(own: u64, asked: u64) -> Self {
        Self {
            own,
            floor: FLOOR.max(own / 5 * 3).min(asked).min(own) & !0xFFFF,
            goal: own,
            looked: None,
            changed: None,
            over: None,
            least: None,
            shed: None,
            kept: None,
            refused: None,
            brim: false,
            storm: None,
            open: None,
            opens: 0,
            blind: None,
            generate: [None; 2],
            tally: Tally::default(),
        }
    }

    fn allowed(&self) -> u64 {
        if self.brim { self.goal.saturating_add(BRIM).min(self.own) } else { self.goal }
    }

    fn due(&self, now: Instant) -> bool {
        self.looked.is_none_or(|l| since(now, l) >= EVERY)
    }

    fn go(&mut self, now: Instant, to: u64, why: Why) -> Option<(u64, u64, Why)> {
        let from = self.goal;
        if to == from {
            return None;
        }
        self.goal = to;
        self.changed = Some((now, why));
        match why {
            Why::Held => self.tally.held += 1,
            Why::Asked => {
                self.tally.asked += 1;
                self.tally.asked_bytes += from - to;
            }
            Why::Storm | Why::Kept => self.tally.opened += 1,
            Why::Room | Why::Blind => {}
        }
        Some((from, to, why))
    }

    fn owed(&mut self, now: Instant, on: [bool; 2]) -> u64 {
        for (at, on) in self.generate.iter_mut().zip(on) {
            *at = on.then(|| at.unwrap_or(now));
        }
        let owes = match self.generate {
            [None, _] => false,
            [_, Some(ran)] => since(now, ran) < FRAME_GEN_MADE,
            [Some(asked), None] => since(now, asked) < FRAME_GEN_MOST,
        };
        if owes { FRAME_GEN } else { 0 }
    }

    fn settled(&mut self, now: Instant, pool: u64) -> u64 {
        let (from, before, here) = self.least.unwrap_or((now, pool, pool));
        let here = here.min(pool);
        self.least = Some(if since(now, from) >= FOLLOWS { (now, here, pool) } else { (from, before, here) });
        before.min(here)
    }

    fn wait_out(&mut self, now: Instant, pool: u64, refused: bool) {
        if refused {
            let from = self.refused.filter(|(_, last)| since(now, *last) <= REFUSED_GAP).map_or(now, |(from, _)| from);
            self.refused = Some((from, now));
            if since(now, from) >= REFUSED_HOLD && self.shed.is_none() && self.goal < self.own {
                self.brim = true;
            }
        } else if pool <= self.goal {
            self.brim = false;
        }
    }

    fn step(&mut self, now: Instant, look: Look) -> Option<(u64, u64, Why)> {
        let broken = look.waiting || self.looked.is_some_and(|l| since(now, l) > GAP);
        self.looked = Some(now);
        let owed = self.owed(now, look.generate);
        let pool = look.pool;
        let settled = self.settled(now, pool);
        if broken {
            (self.over, self.storm, self.refused, self.shed) = (None, None, None, None);
        }
        if look.waiting {
            return None;
        }
        self.wait_out(now, pool, look.refusals > 0 || look.starved);
        self.tally.looks += 1;
        if self.goal < self.own {
            self.tally.refused += look.refusals;
            self.tally.full += u32::from(pool.saturating_add(MIB) >= self.allowed());
        }

        if look.refusals >= STORM && self.goal < self.own {
            if since(now, *self.storm.get_or_insert(now)) >= STORM_HOLD {
                self.open = Some(now + OPEN * (1 << self.opens));
                self.opens = (self.opens + 1).min(MOST_OPENS);
                (self.storm, self.shed, self.over, self.brim) = (None, None, None, false);
                return self.go(now, self.own, Why::Storm);
            }
        } else {
            self.storm = None;
        }

        let Some(card) = look.card.filter(|c| c.budget > 0) else {
            self.over = None;
            let blind = *self.blind.get_or_insert(now);
            return if since(now, blind) >= BLIND { self.go(now, self.own, Why::Blind) } else { None };
        };
        self.blind = None;
        let line = line(&card, owed);
        let filled = card.used.saturating_sub(card.empty);
        self.tally.past_line += u32::from(filled > line);
        self.tally.past_target += u32::from(card.used > card.target);
        if self.open.is_some_and(|until| now < until) {
            return None;
        }
        self.open = None;
        self.kept = self.kept.filter(|(until, _)| now < *until);

        if pool > self.allowed().saturating_add(SLACK) {
            let (from, was) = *self.shed.get_or_insert((now, pool));
            if since(now, from) >= SHED_WITHIN {
                if pool.saturating_add(STEP) > was {
                    let needs = pool.saturating_add(UP_LEAST).next_multiple_of(STEP).min(self.own);
                    self.kept = Some((now + KEPT_FOR, needs));
                    (self.shed, self.over) = (None, None);
                    return self.go(now, needs, Why::Kept);
                }
                self.shed = Some((now, pool));
            }
        } else {
            self.shed = None;
        }

        let past = filled > line;
        let over = if past { since(now, *self.over.get_or_insert(now)) } else { Duration::ZERO };
        if !past {
            self.over = None;
        }
        let own = self.own;
        let to_step = |bytes: u64| if bytes >= own { own } else { bytes / STEP * STEP };
        let least = self.kept.map_or(self.floor, |(_, needs)| needs.max(self.floor));
        let want = to_step(fits(if past { pool } else { settled }, filled, line)).max(least).min(self.own);
        let (at, why) = self.changed.map_or((None, Why::Room), |(at, why)| (Some(at), why));
        let rested = |wait: Duration| at.is_none_or(|at| since(now, at) >= wait);

        if want < self.goal {
            let holds = pool.next_multiple_of(STEP).min(self.own);
            let hold = want.max(holds);
            if hold < self.goal {
                return self.go(now, hold, Why::Held);
            }
            if !past || over < OVER_HOLD || self.shed.is_some() || !rested(PACE) || want >= pool {
                return None;
            }
            let ask = ((pool - want) / 4).clamp(ASK[0], ASK[1]);
            let to = to_step(pool - ask.min(pool)).max(want).min(self.goal);
            return self.go(now, to, Why::Asked);
        }
        let wait = if why == Why::Asked { UP_AFTER_ASK } else { UP_AFTER };
        let worth = want >= self.goal.saturating_add(UP_LEAST) || want == self.own;
        if card.used < line && worth && rested(wait) {
            return self.go(now, want, Why::Room);
        }
        None
    }
}

static STRICT: Mutex<Option<(Strict, Option<Instant>)>> = Mutex::new(None);
static ON: AtomicBool = AtomicBool::new(false);

pub(super) fn on() -> bool {
    ON.load(Relaxed)
}

pub(super) fn arm(own: u64, asked: u64) -> bool {
    if own == 0 || !leila_core::switch::on("LEILA_CARD_STRICT") {
        return false;
    }
    let known = super::title().pause != 0 && super::LOAD_NOW.load(Relaxed) != 0;
    let on = known && crate::evict::pages();
    if on {
        let keep = leila_core::switch::word("LEILA_STREAM_CATEGORIES", &["keep", "scale"]) == Some("keep");
        super::RESTORE_KEEP.store(keep, Relaxed);
        super::RELIEF_ASKED.store(asked, Relaxed);
        super::RELIEF_WRITTEN.store(0, Relaxed);
        super::RELIEF_GOAL.store(0, Relaxed);
        *STRICT.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some((Strict::new(own, asked), None));
    }
    ON.store(on, Relaxed);
    tracing::info!(
        on,
        title_waits_known = known,
        "card memory: a strict limit, streamed memory is held back before the card's target (LEILA_CARD_STRICT; needs a \
         card with memory of its own)"
    );
    on
}

pub(super) fn tick() {
    super::note_starved(super::title());
    let Ok(mut g) = STRICT.try_lock() else { return };
    let Some((s, said)) = g.as_mut() else { return };
    let now = Instant::now();
    if !s.due(now) {
        return;
    }
    let Some((refused, pool, _)) = super::pressure_sample() else { return };
    let empty = crate::texheap::bytes().map_or(0, |[heaps, taken]| heaps.saturating_sub(taken));
    let card = crate::cardmem::figures().map(|f| Card { used: f.used, empty, budget: f.budget, target: f.target() });
    let waiting = super::title_waits(super::title());
    let look = Look {
        card,
        pool,
        refusals: refused.saturating_sub(super::RELIEF_REFUSED.swap(refused, Relaxed)),
        starved: super::RELIEF_STARVED.swap(false, Relaxed),
        waiting,
        generate: [
            crate::dlssfg::asked_of_others() > 0 || crate::dlssfg::asked_of_xess() > 0,
            crate::dlssfg::generated_each() > 0,
        ],
    };
    let before = s.allowed();
    let moved = s.step(now, look);
    let allowed = s.allowed();
    if allowed != before {
        super::RELIEF_GOAL.store(allowed, Relaxed);
    }
    let own = s.own;
    let from = *said.get_or_insert(now);
    let t = s.tally;
    let done = since(now, from) >= SAY_EVERY;
    if done {
        s.tally = Tally::default();
        *said = Some(now);
    }
    drop(g);
    static WAITED: AtomicBool = AtomicBool::new(false);
    if allowed != before || WAITED.swap(waiting, Relaxed) != waiting {
        super::Locked::take().settle();
    }
    if let Some((from, to, why @ (Why::Storm | Why::Kept | Why::Blind))) = moved {
        tracing::info!(
            pool_used_mb = pool >> 20,
            "card memory: the strict limit of the streamed pool goes from {} MB to {} MB: {}",
            from >> 20,
            to >> 20,
            match why {
                Why::Storm => "the title tried refused loads again and again",
                Why::Kept => "the title let go of nothing for it",
                _ => "the system reports no figures",
            }
        );
    }
    if done && (t.held > 0 || t.asked > 0 || t.opened > 0 || t.full > 0 || t.past_line > 0) {
        tracing::info!(
            "card memory: strict limit in the last {} s: lowered to what the pool held {} times, {} MB asked back in {} steps, gave way \
             {} times; of {} looks it held the pool back at {}, the card past the line at {} and past the target at {}; \
             {} loads refused under the limit; the streamed pool holds {} MB, its limit {} MB of {}; the card {} of {} MB",
            since(now, from).as_secs(),
            t.held,
            t.asked_bytes >> 20,
            t.asked,
            t.opened,
            t.looks,
            t.full,
            t.past_line,
            t.past_target,
            t.refused,
            pool >> 20,
            allowed >> 20,
            own >> 20,
            card.map_or(0, |c| c.used >> 20),
            card.map_or(0, |c| c.budget >> 20),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const OWN: u64 = 3977 * MIB;
    const ASKED: u64 = 3584 * MIB;
    const BUDGET: u64 = 7238 * MIB;

    fn card(used: u64, empty: u64) -> Card {
        Card { used, empty, budget: BUDGET, target: BUDGET - BUDGET / 16 }
    }

    struct Sim {
        strict: Strict,
        now: Instant,
        rest: u64,
        wants: u64,
        holds: u64,
        pool: u64,
        empty: u64,
        refusals: u64,
        waiting: bool,
        generate: [bool; 2],
        blind: bool,
        most: u64,
        moves: Vec<(u64, u64, Why)>,
    }

    impl Sim {
        fn new(rest: u64, pool: u64, wants: u64) -> Self {
            Self {
                strict: Strict::new(OWN, ASKED),
                now: Instant::now(),
                rest: rest * MIB,
                wants: wants * MIB,
                holds: 0,
                pool: pool * MIB,
                empty: 0,
                refusals: 0,
                waiting: false,
                generate: [false; 2],
                blind: false,
                most: 0,
                moves: Vec::new(),
            }
        }
        fn used(&self) -> u64 {
            self.rest + self.pool + self.empty
        }
        fn run(&mut self, seconds: u64) {
            for _ in 0..seconds * 4 {
                self.now += EVERY;
                let look = Look {
                    card: (!self.blind).then(|| card(self.used(), self.empty)),
                    pool: self.pool,
                    refusals: self.refusals,
                    starved: false,
                    waiting: self.waiting,
                    generate: self.generate,
                };
                self.moves.extend(self.strict.step(self.now, look));
                let allowed = if self.waiting { OWN } else { self.strict.allowed() };
                self.pool = if self.pool > allowed {
                    (self.pool - 16 * MIB).max(allowed).max(self.holds.min(self.pool))
                } else {
                    (self.pool + 32 * MIB).min(allowed).min(self.wants.max(self.pool))
                };
                self.most = self.most.max(self.used());
            }
        }
        fn whys(&self) -> Vec<Why> {
            self.moves.iter().map(|m| m.2).collect()
        }
    }

    #[test]
    fn the_line_leaves_a_burst_under_the_target_and_room_for_what_is_owed() {
        let c = card(0, 0);
        assert_eq!((c.target - line(&c, 0)) >> 20, 226);
        assert_eq!(line(&c, 0) - line(&c, FRAME_GEN), FRAME_GEN);
        assert_eq!((BUDGET - line(&c, 0)) >> 20, 678);
        let small = Card { budget: 3400 * MIB, target: 3144 * MIB, ..c };
        assert_eq!(small.target - line(&small, 0), BURST[0]);
        assert_eq!((line(&small, 0) - line(&small, FRAME_GEN)) >> 20, 283);
        let large = Card { budget: 23000 * MIB, target: 21562 * MIB, ..c };
        assert_eq!(large.target - line(&large, 0), BURST[1]);
        assert_eq!(line(&Card { budget: 100 * MIB, target: 0, ..c }, 0), 0);
    }

    #[test]
    fn the_pool_fits_what_is_left_under_the_line() {
        assert_eq!(fits(3000, 6000, 6500), 3500);
        assert_eq!(fits(3000, 6900, 6500), 2600);
        assert_eq!(fits(100, 6900, 6500), 0);
        assert_eq!(fits(3000, 6500, 6500), 3000);
    }

    #[test]
    fn the_categories_stay_a_tenth_under_the_pool() {
        assert_eq!(categories(OWN, ASKED, OWN), ASKED);
        assert_eq!(categories(OWN, OWN, OWN), OWN);
        assert_eq!(categories(3000 * MIB, OWN, OWN), 2700 * MIB);
        assert!(categories(3000 * MIB, ASKED, OWN) <= 2700 * MIB);
        assert!(categories(3000 * MIB, 2400 * MIB, OWN) < 1811 * MIB, "a launch that asked for less keeps its share");
        assert_eq!(categories(0, ASKED, 0), ASKED);
    }

    #[test]
    fn a_card_with_room_is_never_touched() {
        let mut s = Sim::new(1500, 2500, 3977);
        s.run(600);
        assert!(s.moves.is_empty(), "{:?}", s.moves);
        assert_eq!((s.pool, s.strict.tally.held, s.strict.tally.past_line), (OWN, 0, 0));
    }

    #[test]
    fn a_burst_stops_before_the_target() {
        let mut s = Sim::new(3500, 2600, 3977);
        let c = card(0, 0);
        s.run(120);
        assert!(s.most <= c.target, "{} MB", s.most >> 20);
        assert!(s.used() <= line(&c, 0) + STEP && s.used() + 2 * UP_LEAST > line(&c, 0), "{} MB", s.used() >> 20);
        assert!(s.whys().contains(&Why::Held));
        let moves = s.moves.len();
        s.run(600);
        assert!(s.moves.len() <= moves + 2, "{:?}", s.moves);
    }

    #[test]
    fn a_full_card_gets_memory_back_and_not_under_the_floor() {
        let mut s = Sim::new(3562, 3977, 3977);
        s.run(120);
        assert!(s.used() <= line(&card(0, 0), 0) + STEP, "{} MB", s.used() >> 20);
        assert!(s.strict.tally.asked > 1 && s.strict.tally.asked_bytes > 512 * MIB);
        s.rest = 6000 * MIB;
        s.run(600);
        assert_eq!(s.strict.goal, 2400 * MIB);
    }

    #[test]
    fn room_for_frame_generation_is_made_before_it_runs_and_given_back_after() {
        let mut s = Sim::new(3000, 3000, 3977);
        s.run(60);
        let free = s.used();
        s.generate = [true, false];
        s.run(60);
        assert!(s.used() + FRAME_GEN <= free + 2 * STEP, "{} MB, {} before", s.used() >> 20, free >> 20);
        s.generate = [true, true];
        s.rest += FRAME_GEN;
        s.run(60);
        assert!(s.used() <= line(&card(0, 0), 0) + STEP);
        assert!(s.most <= card(0, 0).target);
        assert_eq!(s.strict.owed(s.now, [true, true]), 0);
        assert_eq!(s.strict.owed(s.now, [false, false]), 0);
        assert_eq!(s.strict.owed(s.now, [true, false]), FRAME_GEN);
        assert_eq!(s.strict.owed(s.now + FRAME_GEN_MOST, [true, false]), 0);
    }

    #[test]
    fn a_pool_that_gives_nothing_back_is_left_alone() {
        let mut s = Sim::new(3562, 3900, 3900);
        s.holds = 3900 * MIB;
        s.run(60);
        assert_eq!(s.moves.last().map(|m| m.2), Some(Why::Kept), "{:?}", s.moves);
        assert!(s.strict.goal >= 3900 * MIB);
        let moves = s.moves.len();
        s.run(500);
        assert_eq!(s.moves.len(), moves);
    }

    #[test]
    fn refused_loads_get_a_little_more_once() {
        let mut s = Sim::new(3700, 2600, 3977);
        s.run(120);
        let goal = s.strict.goal;
        s.refusals = 3;
        s.run(1);
        assert_eq!(s.strict.allowed(), goal);
        s.run(2);
        assert_eq!(s.strict.allowed(), goal + BRIM);
        s.run(1);
        assert!(s.used() <= card(0, 0).target);
        assert!(s.strict.allowed() <= goal + BRIM);
    }

    #[test]
    fn a_storm_of_refusals_opens_the_pool_for_a_while() {
        let mut s = Sim::new(3700, 2600, 3977);
        s.run(60);
        s.refusals = 20_000;
        s.run(3);
        assert_eq!((s.moves.last().unwrap().2, s.strict.goal), (Why::Storm, OWN));
        s.refusals = 0;
        s.run(50);
        assert_eq!(s.strict.goal, OWN);
        s.run(30);
        assert!(s.strict.goal < OWN);
        s.refusals = 20_000;
        s.run(3);
        s.refusals = 0;
        s.run(110);
        assert_eq!(s.strict.goal, OWN);
    }

    #[test]
    fn while_the_title_waits_nothing_is_decided() {
        let mut s = Sim::new(3562, 3000, 3977);
        s.waiting = true;
        s.run(60);
        assert!(s.moves.is_empty() && s.pool == OWN);
        s.waiting = false;
        s.run(120);
        assert!(s.used() <= line(&card(0, 0), 0) + STEP, "{} MB", s.used() >> 20);
    }

    #[test]
    fn empty_heaps_cut_nothing_and_raise_nothing() {
        let mut s = Sim::new(2800, 3300, 3300);
        s.empty = 700 * MIB;
        s.run(120);
        assert!(s.whys().iter().all(|w| *w == Why::Held), "{:?}", s.moves);
        assert_eq!(s.pool, 3300 * MIB);
    }

    #[test]
    fn without_figures_the_pool_has_its_own_size() {
        let mut s = Sim::new(3700, 2600, 3977);
        s.run(60);
        assert!(s.strict.goal < OWN);
        s.blind = true;
        s.run(4);
        assert!(s.strict.goal < OWN);
        s.run(3);
        assert_eq!(s.strict.goal, OWN);
    }

    #[test]
    fn the_floor_is_a_share_of_the_titles_own() {
        assert_eq!(Strict::new(OWN, ASKED).floor, 2400 * MIB);
        assert_eq!(Strict::new(OWN, 2048 * MIB).floor, 2048 * MIB);
        assert_eq!(Strict::new(6236 * MIB, 6236 * MIB).floor, (6236 * MIB / 5 * 3) & !0xFFFF);
    }
}
