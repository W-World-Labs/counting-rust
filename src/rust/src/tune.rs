// Online search uses only completed requests. An epoch identifies both the HTTP
// executor and the aggregation pool; old requests drain on their original executor.
use super::*;
use std::sync::{
    Mutex,
    atomic::{AtomicUsize, Ordering::Relaxed},
};
use tokio::runtime::Handle;

pub type Mode = Arc<AtomicUsize>;
const HTTP: usize = 1;
pub const SMALL: usize = 2;
const WINDOW: Duration = Duration::from_millis(250);
const TIMEOUT: Duration = Duration::from_secs(2);
const HOLD: Duration = Duration::from_secs(30);
const MIN_SAMPLES: usize = 1024;

#[derive(Clone, Copy, Debug)]
struct Score {
    rate: f64,
    p99: u32,
    pixels: f64,
    load: f64,
}
impl Score {
    fn comparable(self, b: Self) -> bool {
        (self.pixels - b.pixels).abs() < 0.20
            && self.load.max(b.load) <= self.load.min(b.load) * 2.0
    }
    fn better(self, b: Self) -> bool {
        // Require a material improvement and limit the regression in the other metric.
        (self.rate > b.rate * 1.05 && self.p99 as f64 <= b.p99 as f64 * 1.05)
            || (self.rate >= b.rate * 0.95 && (self.p99 as f64) < b.p99 as f64 * 0.90)
    }
}

struct Search {
    best: usize,
    reference: Option<Score>,
    probes: usize,
    warm: bool,
    until: Instant,
}
impl Search {
    fn reset(now: Instant) -> Self {
        Self {
            best: 0,
            reference: None,
            probes: 0,
            warm: false,
            until: now,
        }
    }
    fn step(&mut self, now: Instant, active: usize, score: Score) -> (usize, &'static str) {
        if self.reference.is_none() && now < self.until {
            return (0, "hold");
        }
        if score.load < 2.0 || self.reference.is_some_and(|r| !score.comparable(r)) {
            *self = Self::reset(now);
            return (0, "load");
        }
        if now < self.until {
            if self.best != 0
                && self.reference.is_some_and(|base| {
                    score.p99 as f64 > base.p99 as f64 * 1.4 || score.rate < base.rate * 0.75
                })
            {
                *self = Self::reset(now);
                self.until = now + HOLD;
                return (0, "rollback");
            }
            return (self.best, "hold");
        }
        if !self.warm {
            self.warm = true;
            self.reference = Some(score);
            return (active, "warmup");
        }
        if self.probes == 0 {
            self.reference = Some(score);
            self.best = active;
        } else if let Some(base) = self.reference {
            if score.p99 as f64 > base.p99 as f64 * 1.4 || score.rate < base.rate * 0.75 {
                self.probes = 0;
                self.until = now + Duration::from_secs(3);
                return (self.best, "rollback");
            }
            if score.better(base) {
                self.best = active;
                self.reference = Some(score);
            }
        }
        // Flip one axis at a time, then test the joint alternative.
        if self.probes < 3 {
            self.probes += 1;
            (active ^ [0, SMALL, HTTP, SMALL][self.probes], "probe")
        } else {
            self.until = now + HOLD;
            self.probes = 0;
            (self.best, "select")
        }
    }
}

struct Window {
    start: Instant,
    samples: Vec<u32>,
    load: usize,
    pixels: usize,
    recent: usize,
    search: Search,
}
impl Window {
    fn clear(&mut self, now: Instant) {
        self.start = now;
        self.samples.clear();
        self.load = 0;
        self.pixels = 0;
        self.recent = 0;
    }
    fn score(&mut self, elapsed: Duration) -> Score {
        let n = self.samples.len();
        let p99 = *self.samples.select_nth_unstable(n - n / 100 - 1).1;
        Score {
            rate: n as f64 / elapsed.as_secs_f64(),
            p99,
            pixels: self.pixels as f64 / n as f64,
            load: self.load as f64 / n as f64,
        }
    }
}

pub struct Tuner {
    mode: Mode,
    active: AtomicUsize,
    window: Mutex<Window>,
    other: Handle,
    http: [usize; 2],
    shards: [usize; 2],
}

pub struct Visit {
    tuner: Arc<Tuner>,
    epoch: usize,
    start: Instant,
    load: usize,
    pixel: bool,
}
impl Drop for Visit {
    fn drop(&mut self) {
        self.tuner.active.fetch_sub(1, Relaxed);
    }
}
impl Visit {
    pub fn executor(&self) -> Option<Handle> {
        (self.epoch & HTTP != 0).then(|| self.tuner.other.clone())
    }
    pub fn finish(self, failed: bool) {
        let t = &self.tuner;
        let mut w = t.window.lock().unwrap();
        if t.mode.load(Relaxed) != self.epoch {
            return;
        }
        let now = Instant::now();
        if w.samples.is_empty() && w.search.reference.is_none() {
            w.start = self.start;
        }
        let elapsed = now.duration_since(w.start);
        if failed || elapsed > TIMEOUT {
            t.reset(&mut w, now, failed);
            return;
        }
        w.samples.push(
            now.duration_since(self.start)
                .as_micros()
                .clamp(1, u32::MAX as u128) as u32,
        );
        w.load += self.load;
        w.pixels += usize::from(self.pixel);
        // Catch a route change even in the middle of a measurement window.
        w.recent += usize::from(self.pixel);
        if w.samples.len().is_multiple_of(128) {
            let fraction = w.recent as f64 / 128.;
            w.recent = 0;
            if w.search
                .reference
                .is_some_and(|v| (v.pixels - fraction).abs() > 0.5)
            {
                w.search = Search::reset(now);
                w.clear(now);
                t.switch(0, "mix", None);
                return;
            }
        }
        if w.samples.len() < MIN_SAMPLES || (elapsed < WINDOW && w.samples.len() < 32768) {
            return;
        }
        let score = w.score(elapsed);
        let (next, why) = w.search.step(now, self.epoch & 3, score);
        w.clear(now);
        t.switch(next, why, Some(score));
    }
}

impl Tuner {
    pub fn start(mode: Mode, other: Handle, http: [usize; 2], shards: usize) -> Arc<Self> {
        let now = Instant::now();
        let t = Arc::new(Self {
            mode,
            active: AtomicUsize::new(0),
            http,
            shards: [shards, shards / 2],
            other,
            window: Mutex::new(Window {
                start: now,
                samples: Vec::with_capacity(32768),
                load: 0,
                pixels: 0,
                recent: 0,
                search: Search::reset(now),
            }),
        });
        let weak = Arc::downgrade(&t);
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(WINDOW).await;
                let Some(t) = weak.upgrade() else { break };
                let mut w = t.window.lock().unwrap();
                if w.start.elapsed() > TIMEOUT {
                    t.reset(&mut w, Instant::now(), false);
                }
            }
        });
        t
    }
    pub fn begin(self: &Arc<Self>, pixel: bool) -> Visit {
        Visit {
            tuner: self.clone(),
            epoch: self.mode.load(Relaxed),
            start: Instant::now(),
            load: self.active.fetch_add(1, Relaxed) + 1,
            pixel,
        }
    }
    pub async fn drain(&self) {
        while self.active.load(Relaxed) > 0 {
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
    }
    fn reset(&self, w: &mut Window, now: Instant, failed: bool) {
        let cooldown = w.search.until;
        let failed_before = w.search.reference.is_none();
        w.search = Search::reset(now);
        if failed_before {
            w.search.until = cooldown;
        }
        if failed {
            w.search.until = now + HOLD;
        }
        w.clear(now);
        self.switch(0, if failed { "error" } else { "idle" }, None);
    }
    fn switch(&self, next: usize, why: &str, score: Option<Score>) {
        let old = self.mode.load(Relaxed);
        if old & 3 == next && !matches!(why, "select" | "rollback") {
            return;
        }
        self.mode.store((old & !3).wrapping_add(4) | next, Relaxed);
        let (rate, p99) = score.map_or((0, 0), |v| (v.rate as usize, v.p99));
        eprintln!(
            "Counting tune {why} from_http={} from_shards={} rps={rate} p99_us={p99} http={} shards={}",
            self.http[old & 1],
            self.shards[(old >> 1) & 1],
            self.http[next & 1],
            self.shards[next >> 1]
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(rate: f64, p99: u32) -> Score {
        Score {
            rate,
            p99,
            load: 20.,
            pixels: 0.5,
        }
    }

    #[test]
    fn search_prefers_low_tail_and_holds_then_restarts() {
        let now = Instant::now();
        let mut s = Search::reset(now);
        let base = sample(10000., 100);
        assert_eq!(s.step(now, 0, base), (0, "warmup"));
        assert_eq!(s.step(now, 0, base), (SMALL, "probe"));
        assert_eq!(
            s.step(now, SMALL, sample(9700., 80)),
            (SMALL | HTTP, "probe")
        );
        assert_eq!(
            s.step(now, SMALL | HTTP, sample(11500., 95)),
            (HTTP, "probe")
        );
        assert_eq!(s.step(now, HTTP, base), (SMALL, "select"));
        assert_eq!(s.step(now, SMALL, base), (SMALL, "hold"));
        assert_eq!(s.step(now + HOLD, SMALL, base), (0, "probe"));
        assert_eq!(
            s.step(now + HOLD, 0, sample(9000., 150)),
            (SMALL, "rollback")
        );
    }

    #[test]
    fn low_load_mix_and_regressions() {
        let now = Instant::now();
        let base = sample(10000., 100);
        for bad in [sample(11000., 160), sample(6400., 80)] {
            let mut s = Search::reset(now);
            assert_eq!(s.step(now, 0, Score { load: 1., ..base }), (0, "load"));
            s.step(now, 0, base);
            s.step(now, 0, base);
            assert_eq!(s.step(now, SMALL, bad), (0, "rollback"));
            assert_eq!(s.step(now, 0, Score { pixels: 1., ..base }), (0, "load"));
        }
    }

    #[tokio::test]
    async fn epochs_drain_ignore_stale_samples_and_recover() {
        let mode = Mode::default();
        let t = Tuner::start(mode.clone(), Handle::current(), [4, 2], 3);
        let stale = t.begin(false);
        t.switch(HTTP | SMALL, "probe", None);
        stale.finish(false);
        assert!(t.window.lock().unwrap().samples.is_empty());
        let visit = t.begin(true);
        assert!(visit.executor().is_some());
        visit.finish(true);
        assert_eq!(mode.load(Relaxed) & 3, 0);
        assert!(t.window.lock().unwrap().search.until > Instant::now());
        t.switch(HTTP, "probe", None);
        {
            let mut w = t.window.lock().unwrap();
            w.search.reference = Some(Score {
                pixels: 0.,
                ..sample(1000., 100)
            });
            w.samples.extend(1..=1000);
            assert_eq!(w.score(Duration::from_secs(1)).p99, 990);
            w.clear(Instant::now());
        }
        for _ in 0..128 {
            t.begin(true).finish(false);
        }
        assert_eq!(mode.load(Relaxed) & 3, 0);
        let canceled = t.begin(false);
        drop(canceled);
        t.drain().await;
    }
}
