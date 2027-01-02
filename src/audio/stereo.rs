use std::f32::consts::{FRAC_PI_4, SQRT_2};
use std::f64::consts::PI;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Crossfeed {
    #[default]
    Off,
    Light,
    Medium,
    Strong,
}

impl Crossfeed {
    pub const ALL: [Self; 4] = [Self::Off, Self::Light, Self::Medium, Self::Strong];

    pub fn label(self) -> &'static str {
        match self {
            Self::Off => crate::tr!("ui-off"),
            Self::Light => crate::tr!("ui-crossfeed-light"),
            Self::Medium => crate::tr!("ui-crossfeed-medium"),
            Self::Strong => crate::tr!("ui-crossfeed-strong"),
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Light => "light",
            Self::Medium => "medium",
            Self::Strong => "strong",
        }
    }

    pub fn from_key(key: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|c| c.key() == key)
            .unwrap_or_default()
    }

    fn filter(self) -> Option<(f64, f64)> {
        match self {
            Self::Off => None,
            Self::Light => Some((650.0, 9.5)),
            Self::Medium => Some((700.0, 6.0)),
            Self::Strong => Some((700.0, 4.5)),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Settings {
    pub crossfeed: Crossfeed,
    pub mono: bool,
    pub balance: i8,
}

impl Settings {
    fn to_bits(self) -> u32 {
        self.crossfeed as u32
            | (self.mono as u32) << 8
            | (self.balance.clamp(-100, 100) as u8 as u32) << 16
    }

    fn from_bits(bits: u32) -> Self {
        let crossfeed = Crossfeed::ALL
            .get((bits & 0xff) as usize)
            .copied()
            .unwrap_or_default();
        Self {
            crossfeed,
            mono: bits >> 8 & 1 == 1,
            balance: (bits >> 16) as u8 as i8,
        }
    }
}

#[derive(Default)]
pub struct StereoParams(AtomicU32);

impl StereoParams {
    pub fn set(&self, s: Settings) {
        self.0.store(s.to_bits(), Ordering::Relaxed);
    }
}

fn balance_gains(pan: f32) -> [f32; 2] {
    if pan == 0.0 {
        return [1.0, 1.0];
    }
    let t = (pan.clamp(-1.0, 1.0) + 1.0) * FRAC_PI_4;
    [(SQRT_2 * t.cos()).max(0.0), SQRT_2 * t.sin()]
}

#[derive(Clone, Copy)]
struct Coefs {
    a0_lo: f64,
    b1_lo: f64,
    a0_hi: f64,
    a1_hi: f64,
    b1_hi: f64,
    gain: f64,
}

impl Coefs {
    fn new((cut, feed_db): (f64, f64), rate: f64) -> Self {
        let lo_db = feed_db * -5.0 / 6.0 - 3.0;
        let hi_db = feed_db / 6.0 - 3.0;
        let g_lo = 10f64.powf(lo_db / 20.0);
        let g_hi = 1.0 - 10f64.powf(hi_db / 20.0);
        let cut_hi = cut * 2f64.powf((lo_db - 20.0 * g_hi.log10()) / 12.0);
        let (x_lo, x_hi) = (
            (-2.0 * PI * cut / rate).exp(),
            (-2.0 * PI * cut_hi / rate).exp(),
        );
        Self {
            a0_lo: g_lo * (1.0 - x_lo),
            b1_lo: x_lo,
            a0_hi: 1.0 - g_hi * (1.0 - x_hi),
            a1_hi: -x_hi,
            b1_hi: x_hi,
            gain: 1.0 / (1.0 - g_hi + g_lo),
        }
    }
}

#[derive(Clone, Copy, Default)]
struct Delays {
    lo: [f64; 2],
    hi: [f64; 2],
    last: [f64; 2],
}

const RAMP_MS: f32 = 20.0;

pub struct Stereo {
    params: Arc<StereoParams>,
    rate: f64,
    step: f32,
    bits: u32,
    want: Settings,
    crossfeed: Crossfeed,
    coefs: Option<Coefs>,
    delays: Delays,
    mix: f32,
    mono: f32,
    pan: f32,
    gains: [f32; 2],
    idle: bool,
}

impl Stereo {
    pub fn new(params: Arc<StereoParams>, rate: u32) -> Self {
        let rate = rate.max(1) as f64;
        let mut s = Self {
            params,
            rate,
            step: 1.0 / (rate as f32 * RAMP_MS / 1000.0).max(1.0),
            bits: 0,
            want: Settings::default(),
            crossfeed: Crossfeed::Off,
            coefs: None,
            delays: Delays::default(),
            mix: 0.0,
            mono: 0.0,
            pan: 0.0,
            gains: [1.0; 2],
            idle: false,
        };

        s.read();
        s.set_crossfeed();
        (s.mix, s.mono, s.pan) = s.targets();
        s.gains = balance_gains(s.pan);
        s.glide();
        s
    }

    fn read(&mut self) {
        self.bits = self.params.0.load(Ordering::Relaxed);
        self.want = Settings::from_bits(self.bits);
        self.idle = false;
    }

    fn set_crossfeed(&mut self) {
        self.crossfeed = self.want.crossfeed;
        self.coefs = self.crossfeed.filter().map(|f| Coefs::new(f, self.rate));
        self.delays = Delays::default();
    }

    fn targets(&self) -> (f32, f32, f32) {
        let mix = self.coefs.is_some() && self.crossfeed == self.want.crossfeed && !self.want.mono;
        (
            if mix { 1.0 } else { 0.0 },
            if self.want.mono { 1.0 } else { 0.0 },
            self.want.balance as f32 / 100.0,
        )
    }

    pub fn boosts(&self) -> bool {
        !self.idle && (self.mix > 0.0 || self.pan != 0.0)
    }

    fn glide(&mut self) {
        let step = |v: &mut f32, to: f32, by: f32| {
            *v = if (to - *v).abs() <= by {
                to
            } else {
                *v + by.copysign(to - *v)
            }
        };
        if self.mix == 0.0 && self.crossfeed != self.want.crossfeed {
            self.set_crossfeed();
        }
        let (mix, mono, pan) = self.targets();
        step(&mut self.mix, mix, self.step);
        step(&mut self.mono, mono, self.step);
        if self.pan != pan {
            step(&mut self.pan, pan, self.step * 2.0);
            self.gains = balance_gains(self.pan);
        }
        if self.mix == 0.0 {
            self.delays = Delays::default();
        }
        self.idle = self.want == Settings::default()
            && self.coefs.is_none()
            && self.mono == 0.0
            && self.pan == 0.0;
    }

    fn crossfeed(&mut self, c: Coefs, x: [f32; 2]) -> [f32; 2] {
        let d = &mut self.delays;
        for i in 0..2 {
            let x = x[i] as f64;
            d.lo[i] = c.a0_lo * x + c.b1_lo * d.lo[i];
            d.hi[i] = c.a0_hi * x + c.a1_hi * d.last[i] + c.b1_hi * d.hi[i];
            d.last[i] = x;

            for v in [&mut d.lo[i], &mut d.hi[i]] {
                if v.abs() < 1e-20 {
                    *v = 0.0;
                }
            }
        }
        let out = [
            ((d.hi[0] + d.lo[1]) * c.gain) as f32,
            ((d.hi[1] + d.lo[0]) * c.gain) as f32,
        ];

        if !out.iter().all(|s| s.is_finite()) {
            self.delays = Delays::default();
            return x;
        }
        out
    }

    pub fn process(&mut self, frame: &mut [f32]) {
        if self.params.0.load(Ordering::Relaxed) != self.bits {
            self.read();
        }
        if self.idle {
            return;
        }
        let [l, r, ..] = frame else { return };
        self.glide();
        let mut x = [*l, *r];
        if self.mix > 0.0
            && let Some(c) = self.coefs
        {
            let wet = self.crossfeed(c, x);
            x = std::array::from_fn(|i| x[i] + self.mix * (wet[i] - x[i]));
        }
        if self.mono > 0.0 {
            let mid = (x[0] + x[1]) / 2.0;

            x = if self.mono == 1.0 {
                [mid; 2]
            } else {
                x.map(|s| s + self.mono * (mid - s))
            };
        }
        (*l, *r) = (x[0] * self.gains[0], x[1] * self.gains[1]);
    }
}

#[cfg(test)]
mod tests;
