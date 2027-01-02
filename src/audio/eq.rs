use std::f64::consts::PI;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

pub const BANDS: [f32; 10] = [
    31.25, 62.5, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0,
];
pub const MAX_DB: f32 = 12.0;

pub type Gains = [f32; 10];

pub const PRESETS: [(&str, Gains); 10] = [
    ("Flat", [0.0; 10]),
    (
        "Bass boost",
        [6.0, 5.0, 4.0, 2.0, 0.5, 0.0, 0.0, 0.0, 0.0, 0.0],
    ),
    (
        "Treble boost",
        [0.0, 0.0, 0.0, 0.0, 0.0, 0.5, 2.0, 4.0, 5.0, 6.0],
    ),
    (
        "Vocal",
        [-2.0, -2.0, -1.0, 0.0, 2.0, 3.0, 3.0, 2.0, 0.0, -1.0],
    ),
    ("Rock", [4.0, 3.0, 2.0, 0.0, -1.0, -1.0, 1.0, 2.0, 3.0, 4.0]),
    ("Pop", [-1.0, 1.0, 2.0, 3.0, 2.0, 0.0, -1.0, -1.0, 1.0, 1.0]),
    (
        "Electronic",
        [5.0, 4.0, 1.0, 0.0, -2.0, 0.0, 1.0, 2.0, 4.0, 5.0],
    ),
    (
        "Acoustic",
        [3.0, 3.0, 2.0, 1.0, 1.0, 1.0, 2.0, 3.0, 2.0, 2.0],
    ),
    (
        "Classical",
        [3.0, 2.0, 1.0, 0.0, 0.0, 0.0, -1.0, 1.0, 2.0, 3.0],
    ),
    (
        "Late night",
        [5.0, 4.0, 2.0, 0.0, 0.0, 0.0, 0.0, 1.0, 3.0, 4.0],
    ),
];

pub fn preset_name(gains: &Gains) -> Option<&'static str> {
    PRESETS.iter().find(|(_, g)| g == gains).map(|(n, _)| *n)
}

const Q: f64 = 1.0;

#[derive(Clone, Copy, PartialEq, Debug)]
struct Coefs {
    b0: f64,
    b1: f64,
    b2: f64,
    a1: f64,
    a2: f64,
}

const IDENTITY: Coefs = Coefs {
    b0: 1.0,
    b1: 0.0,
    b2: 0.0,
    a1: 0.0,
    a2: 0.0,
};

fn bands_at(rate: f64) -> usize {
    BANDS.iter().filter(|f| (**f as f64) < rate * 0.45).count()
}

fn design(i: usize, db: f32, rate: f64) -> Coefs {
    if i >= bands_at(rate) {
        return IDENTITY;
    }
    let a = 10f64.powf(db as f64 / 40.0);
    let w0 = 2.0 * PI * BANDS[i] as f64 / rate;
    let (sin, cos) = w0.sin_cos();

    let alpha = sin * ((2.0 * Q).recip().asinh() * w0 / sin).sinh();
    let a0 = 1.0 + alpha / a;
    Coefs {
        b0: (1.0 + alpha * a) / a0,
        b1: -2.0 * cos / a0,
        b2: (1.0 - alpha * a) / a0,
        a1: -2.0 * cos / a0,
        a2: (1.0 - alpha / a) / a0,
    }
}

fn design_all(gains: &Gains, rate: f64) -> [Coefs; 10] {
    std::array::from_fn(|i| design(i, gains[i], rate))
}

fn phi(f: f64, rate: f64) -> f64 {
    let s = (PI * f / rate).sin();
    4.0 * s * s
}

impl Coefs {
    fn power(&self, phi: f64) -> f64 {
        let half = |b0: f64, b1: f64, b2: f64| {
            (b0 + b1 + b2).powi(2) - phi * (b0 * b1 + b1 * b2 + 4.0 * b0 * b2) + phi * phi * b0 * b2
        };
        half(self.b0, self.b1, self.b2) / half(1.0, self.a1, self.a2)
    }
}

fn curve_db(coefs: &[Coefs; 10], f: f64, rate: f64) -> f64 {
    let phi = phi(f, rate);
    10.0 * coefs.iter().map(|c| c.power(phi)).product::<f64>().log10()
}

fn fit(sliders: &Gains, rate: f64) -> Gains {
    const PROTOTYPE_DB: f64 = 17.0;

    const SLIDER_WEIGHT: f64 = 30.0;

    const CAP: f64 = 3.0 * MAX_DB as f64;
    let n = bands_at(rate);
    if sliders.iter().all(|g| *g == 0.0) || n == 0 {
        return [0.0; 10];
    }

    let point = |k: usize| {
        let (i, j) = (k / 2, k.div_ceil(2));
        (
            (BANDS[i] as f64 * BANDS[j] as f64).sqrt(),
            (sliders[i] + sliders[j]) as f64 / 2.0,
        )
    };

    let mut at = [PROTOTYPE_DB; 10];
    let mut out = [0.0; 10];
    for _ in 0..3 {
        let (mut a, mut b) = ([[0.0; 10]; 10], [0.0; 10]);
        let coefs: [Coefs; 10] = std::array::from_fn(|m| design(m, at[m] as f32, rate));
        for k in 0..2 * n - 1 {
            let (f, t) = point(k);
            let (w, phi) = (if k % 2 == 0 { SLIDER_WEIGHT } else { 1.0 }, phi(f, rate));
            let row: [f64; 10] = std::array::from_fn(|m| {
                if m < n {
                    10.0 * coefs[m].power(phi).log10() / at[m]
                } else {
                    0.0
                }
            });
            for i in 0..n {
                b[i] += w * row[i] * t;
                for j in 0..n {
                    a[i][j] += w * row[i] * row[j];
                }
            }
        }
        let x = solve(a, b, n);
        for m in 0..n {
            out[m] = x[m].clamp(-CAP, CAP) as f32;

            at[m] = x[m].abs().clamp(1.0, CAP);
        }
    }
    out
}

fn solve(mut a: [[f64; 10]; 10], mut b: [f64; 10], n: usize) -> [f64; 10] {
    for c in 0..n {
        let p = (c..n)
            .max_by(|&i, &j| a[i][c].abs().total_cmp(&a[j][c].abs()))
            .unwrap_or(c);
        a.swap(c, p);
        b.swap(c, p);
        for r in c + 1..n {
            let k = a[r][c] / a[c][c];
            let pivot = a[c];
            for (x, p) in a[r][c..n].iter_mut().zip(&pivot[c..n]) {
                *x -= k * p;
            }
            b[r] -= k * b[c];
        }
    }
    let mut x = [0.0; 10];
    for c in (0..n).rev() {
        x[c] = (b[c] - (c + 1..n).map(|j| a[c][j] * x[j]).sum::<f64>()) / a[c][c];
    }
    x
}

pub fn response(sliders: &Gains) -> impl Fn(f32) -> f32 + use<> {
    let coefs = design_all(&fit(sliders, 48_000.0), 48_000.0);
    move |f| curve_db(&coefs, f as f64, 48_000.0) as f32
}

fn headroom_db(gains: &Gains, rate: f64) -> f32 {
    let coefs = design_all(gains, rate);
    let db = |f: f64| curve_db(&coefs, f, rate);

    let grid: [f64; 241] = std::array::from_fn(|k| 10.0 * (rate / 20.0).powf(k as f64 / 240.0));
    let around = |k: usize| {
        let (mut lo, mut hi) = (grid[k.saturating_sub(1)], grid[(k + 1).min(240)]);
        for _ in 0..40 {
            let (a, b) = (lo + (hi - lo) / 3.0, hi - (hi - lo) / 3.0);
            if db(a) < db(b) { lo = a } else { hi = b }
        }
        db(lo).max(db(grid[k]))
    };
    let dbs = grid.map(db);

    let tops = (0..=240)
        .filter(|k| (*k == 0 || dbs[k - 1] < dbs[*k]) && (*k == 240 || dbs[k + 1] <= dbs[*k]));
    let peak = tops
        .map(around)
        .chain(dbs.iter().copied())
        .fold(db(0.0).max(0.0), f64::max);

    if peak > 0.0 {
        -(peak + 0.1) as f32
    } else {
        0.0
    }
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    if t >= 1.0 { b } else { a + (b - a) * t }
}

#[derive(Default)]
pub struct EqParams {
    on: AtomicBool,
    gains: [AtomicU32; 10],
    no_clip: AtomicBool,
    version: AtomicU32,
}

impl EqParams {
    pub fn set(&self, on: bool, gains: &Gains, no_clip: bool) {
        self.on.store(on, Ordering::Relaxed);
        for (a, g) in self.gains.iter().zip(gains) {
            a.store(g.clamp(-MAX_DB, MAX_DB).to_bits(), Ordering::Relaxed);
        }
        self.no_clip.store(no_clip, Ordering::Relaxed);
        self.version.fetch_add(1, Ordering::Release);
    }
}

const BLOCKS_PER_SEC: f64 = 1500.0;

const STEP_DB: f32 = 0.25;

const MOVE_DB: f32 = 0.05;

const SETTLE: u32 = 75;

pub struct Eq {
    params: std::sync::Arc<EqParams>,
    rate: f64,
    block: u32,
    seen: u32,
    from: Gains,
    from_pre: f32,
    target: Gains,
    target_pre: f32,
    floor: f32,
    down: u32,
    moving: u32,
    step: u32,
    steps: u32,
    gains: Gains,
    pre: f32,
    pre_gain: f64,
    pre_ramp: f64,
    coefs: [Coefs; 10],
    state: Vec<[[f64; 2]; 10]>,
    frame: u32,
    active: bool,
}

impl Eq {
    pub fn new(params: std::sync::Arc<EqParams>, rate: u32, channels: u16) -> Self {
        let mut eq = Self {
            params,
            rate: rate.max(1) as f64,
            block: (rate as f64 / BLOCKS_PER_SEC).round().max(1.0) as u32,
            seen: 0,
            from: [0.0; 10],
            from_pre: 0.0,
            target: [0.0; 10],
            target_pre: 0.0,
            floor: 0.0,
            down: 0,
            moving: 0,
            step: 0,
            steps: 0,
            gains: [0.0; 10],
            pre: 0.0,
            pre_gain: 1.0,
            pre_ramp: 0.0,
            coefs: [IDENTITY; 10],
            state: vec![[[0.0; 2]; 10]; channels.max(1) as usize],
            frame: 0,
            active: false,
        };

        eq.read();
        eq.step = eq.steps;
        eq.gains = eq.target;
        eq.pre = eq.target_pre;
        eq.pre_gain = 10f64.powf(eq.pre as f64 / 20.0);
        eq.coefs = design_all(&eq.gains, eq.rate);
        eq.active = eq.gains.iter().any(|g| *g != 0.0) || eq.pre != 0.0;
        eq
    }

    fn read(&mut self) {
        let p = &self.params;
        self.seen = p.version.load(Ordering::Acquire);
        let on = p.on.load(Ordering::Relaxed);
        let sliders = if on {
            std::array::from_fn(|i| f32::from_bits(p.gains[i].load(Ordering::Relaxed)))
        } else {
            [0.0; 10]
        };

        let no_clip = p.no_clip.load(Ordering::Relaxed);
        self.target = fit(&sliders, self.rate);
        self.target_pre = if no_clip {
            headroom_db(&self.target, self.rate)
        } else {
            0.0
        };
        self.from = self.gains;
        self.from_pre = self.pre;
        let far = (0..BANDS.len())
            .map(|i| (self.target[i] - self.from[i]).abs())
            .fold(0.0, f32::max);
        self.floor = self.from_pre.min(self.target_pre);
        if no_clip {
            let partway = (1..8).map(|k| {
                headroom_db(
                    &std::array::from_fn(|i| lerp(self.from[i], self.target[i], k as f32 / 8.0)),
                    self.rate,
                )
            });
            let room = partway.fold(self.target_pre, f32::min) - (far * 0.06).min(1.0);

            self.floor = self.floor.min(room);
        }
        let steps = |db: f32| (db / STEP_DB).ceil() as u32;
        (self.down, self.moving) = (
            steps(self.from_pre - self.floor),
            (far / MOVE_DB).ceil() as u32,
        );
        self.step = 0;
        self.steps = self.down + self.moving + SETTLE + steps(self.target_pre - self.floor);
    }

    fn update(&mut self) {
        if self.pre_ramp != 0.0 {
            self.pre_gain = 10f64.powf(self.pre as f64 / 20.0);
            self.pre_ramp = 0.0;
        }
        if self.params.version.load(Ordering::Acquire) != self.seen {
            self.read();
        }
        if self.step < self.steps {
            self.step += 1;

            let along = |start: u32, len: u32| {
                if self.step >= start + len {
                    1.0
                } else {
                    self.step.saturating_sub(start) as f32 / len.max(1) as f32
                }
            };
            let t = along(self.down, self.moving);
            for i in 0..BANDS.len() {
                let g = lerp(self.from[i], self.target[i], t);
                if g != self.gains[i] {
                    self.gains[i] = g;
                    self.coefs[i] = design(i, g, self.rate);
                }
            }

            let pre = if self.step <= self.down {
                lerp(self.from_pre, self.floor, along(0, self.down))
            } else {
                lerp(
                    self.floor,
                    self.target_pre,
                    along(
                        self.down + self.moving + SETTLE,
                        self.steps - self.down - self.moving - SETTLE,
                    ),
                )
            };
            if pre != self.pre {
                self.pre = pre;
                self.pre_ramp = (10f64.powf(pre as f64 / 20.0) - self.pre_gain) / self.block as f64;
            }
            self.active = true;
        }
        if self.active {
            let mut ringing = false;
            for d in self.state.iter_mut().flatten().flatten() {
                if d.abs() < 1e-20 {
                    *d = 0.0;
                }
                ringing |= d.abs() > 1e-9;
            }

            if !ringing
                && self.step == self.steps
                && self.pre == 0.0
                && self.pre_ramp == 0.0
                && self.gains.iter().all(|g| *g == 0.0)
            {
                self.active = false;
                self.state.iter_mut().for_each(|c| *c = [[0.0; 2]; 10]);
            }
        }
    }

    pub fn process(&mut self, s: f32, channel: usize) -> f32 {
        if channel == 0 {
            if self.frame.is_multiple_of(self.block) {
                self.update();
            }
            self.frame = self.frame.wrapping_add(1);
            self.pre_gain += self.pre_ramp;
        }
        if !self.active {
            return s;
        }
        let Some(state) = self.state.get_mut(channel) else {
            return s;
        };
        let mut x = s as f64 * self.pre_gain;
        for ((c, d), g) in self.coefs.iter().zip(state.iter_mut()).zip(&self.gains) {
            if *g == 0.0 && d[0] == 0.0 && d[1] == 0.0 {
                continue;
            }

            let y = c.b0 * x + d[0];
            d[0] = c.b1 * x - c.a1 * y + d[1];
            d[1] = c.b2 * x - c.a2 * y;
            x = y;
        }

        let y = x as f32;
        if !y.is_finite() {
            *state = [[0.0; 2]; 10];
            return 0.0;
        }
        y
    }
}

#[cfg(test)]
mod tests;
