use egui::{Event, MouseWheelSource, MouseWheelUnit, Pos2, Rect};

use super::wheel::{NOTCH_PX, PAUSE, TOUCHPAD_SCALE};
use super::{Action, App};

const STEP: f32 = 5.0;

const NOTCH_PT: f32 = NOTCH_PX / TOUCHPAD_SCALE;

const MIN: f32 = 1.0;

const SETTLE: f64 = 0.3;

const HOLD: f64 = 2.0;

const NEAR: f32 = 1.0;

const END: f32 = 1.0;

pub(super) struct SeekWheel {
    over: Option<Rect>,
    secs: f32,
    target: Option<f32>,
    song: Option<String>,
    sent: Option<f64>,
    last: f64,
    notched: f64,
}

impl Default for SeekWheel {
    fn default() -> Self {
        Self {
            over: None,
            secs: 0.0,
            target: None,
            song: None,
            sent: None,
            last: f64::NEG_INFINITY,
            notched: f64::NEG_INFINITY,
        }
    }
}

impl SeekWheel {
    pub(super) fn hover(&mut self, resp: &egui::Response) {
        if resp.hovered() {
            self.over = Some(
                self.over
                    .map_or(resp.interact_rect, |r| r.union(resp.interact_rect)),
            );
        }
    }

    fn take(
        &mut self,
        events: &mut Vec<Event>,
        time: f64,
        mut pointer: Option<Pos2>,
        pos: f32,
        total: f32,
    ) -> bool {
        let Some(over) = self.over.take().filter(|_| total > 0.0) else {
            return false;
        };

        if events.iter().any(|e| matches!(e, Event::MouseWheel { unit: MouseWheelUnit::Line | MouseWheelUnit::Page, modifiers, .. } if !(modifiers.command || modifiers.ctrl))) {
            self.notched = time;
        }

        if time - self.last >= SETTLE {
            self.secs = 0.0;
        }
        let (before, mut turned) = (events.len(), false);
        events.retain(|e| {
            match e {
                Event::PointerMoved(p) => pointer = Some(*p),
                Event::PointerGone => pointer = None,
                _ => {}
            }
            let Event::MouseWheel {
                unit,
                delta,
                modifiers,
                source,
                ..
            } = e
            else {
                return true;
            };
            if modifiers.command || modifiers.ctrl || !pointer.is_some_and(|p| over.contains(p)) {
                return true;
            }

            if *source == MouseWheelSource::Momentum {
                return false;
            }
            let secs = STEP
                * match unit {
                    MouseWheelUnit::Line | MouseWheelUnit::Page => delta.y,

                    MouseWheelUnit::Point if time - self.notched <= PAUSE => 0.0,
                    MouseWheelUnit::Point => delta.y / NOTCH_PT,
                };

            if secs != 0.0 {
                self.secs += secs;
                turned = true;
            }
            false
        });
        if turned {
            self.last = time;

            if (self.target.is_some() && self.sent.is_none()) || self.secs.abs() >= MIN {
                let secs = std::mem::take(&mut self.secs);
                self.shift(secs, pos, total);
            }
        }
        events.len() != before
    }

    fn shift(&mut self, secs: f32, pos: f32, total: f32) {
        let from = self.target.unwrap_or(pos);

        let last = (total - END).max(from.min(total));
        let t = (from + secs).clamp(0.0, last);

        if self.target != Some(t) && (self.target.is_some() || t != pos) {
            (self.target, self.sent) = (Some(t), None);
        }
    }

    fn key(&mut self, back: bool, repeat: bool, time: f64, pos: f32, total: f32) -> Option<f32> {
        if total <= 0.0 {
            return None;
        }
        let idle = self.target.is_none();
        self.last = time;
        self.shift(if back { -STEP } else { STEP }, pos, total);
        if idle && !repeat && self.target.is_some() {
            self.sent = Some(time);
            return self.target;
        }
        None
    }

    fn settled(&mut self, time: f64) -> Option<f32> {
        if self.sent.is_some() || time - self.last < SETTLE {
            return None;
        }
        self.secs = 0.0;
        self.sent = self.target.map(|_| time);
        self.target
    }

    fn landed(&self, time: f64, pos: f32) -> bool {
        self.sent.is_some_and(|sent| {
            self.target.is_some_and(|t| (pos - t).abs() < NEAR) || time - sent >= HOLD
        })
    }

    fn wait(&self, time: f64) -> Option<f32> {
        let until = match self.sent {
            Some(sent) => sent + HOLD,
            None if self.target.is_some() || self.secs != 0.0 => self.last + SETTLE,
            None => return None,
        };
        Some((until - time).max(0.0) as f32)
    }

    fn stale(&self, shown: Option<f32>, song: Option<&str>) -> bool {
        self.target
            .is_some_and(|t| shown != Some(t) || self.song.as_deref() != song)
    }

    fn reset(&mut self) {
        (self.target, self.secs, self.sent) = (None, 0.0, None);
    }
}

impl App {
    fn seek_length(&self) -> f32 {
        let status = &self.audio.status;
        status
            .duration()
            .map(|d| d.as_secs_f32())
            .or(self.current().and_then(|t| t.duration).map(|d| d as f32))
            .unwrap_or(0.0)
    }

    fn seek_wheel_drop(&mut self) {
        if self.seek_drag == self.seek_wheel.target {
            self.seek_drag = None;
        }
        self.seek_wheel.reset();
    }

    fn seek_wheel_keep(&mut self) {
        let song = self.current_id().map(str::to_owned);
        if self.seek_wheel.stale(self.seek_drag, song.as_deref()) {
            self.seek_wheel_drop();
        }
        self.seek_wheel.song = song;
    }

    pub(super) fn seek_wheel_seeked(&mut self, at: f32) {
        if self
            .seek_wheel
            .target
            .is_some_and(|t| (t - at).abs() > 0.01)
        {
            self.seek_wheel_drop();
        }
    }

    pub(super) fn seek_by_wheel(
        &mut self,
        ctx: &egui::Context,
        events: &mut Vec<Event>,
        time: f64,
    ) {
        self.seek_wheel_keep();
        let total = self.seek_length();
        let pos = self
            .seek_drag
            .unwrap_or(self.audio.status.position_smooth().as_secs_f32())
            .min(total.max(0.0));
        let (down, pointer) = ctx.input(|i| (i.pointer.any_down(), i.pointer.latest_pos()));

        if down {
            self.seek_wheel.over = None;
        }
        if self.seek_wheel.take(events, time, pointer, pos, total) {
            self.wheel.stop_coast();
            if self.seek_wheel.target.is_some() {
                self.seek_drag = self.seek_wheel.target;
            }
        }
    }

    pub(super) fn seek_by_key(&mut self, ctx: &egui::Context, back: bool, repeat: bool) {
        let (down, time) = ctx.input(|i| (i.pointer.any_down(), i.time));
        let played_out = self.ended && self.resume_at.is_none();
        if self.current().is_none() || played_out || down {
            return;
        }
        let total = self.seek_length();
        let pos = self
            .seek_drag
            .unwrap_or(self.audio.status.position_smooth().as_secs_f32())
            .min(total.max(0.0));
        let now = self.seek_wheel.key(back, repeat, time, pos, total);
        if self.seek_wheel.target.is_some() {
            self.seek_drag = self.seek_wheel.target;
        }
        if let Some(t) = now {
            self.apply(Action::Seek(t));
        }

        ctx.request_repaint();
    }

    pub(super) fn seek_wheel_rest(&mut self, ctx: &egui::Context, now: f64) {
        self.seek_wheel_keep();
        if let Some(t) = self.seek_wheel.settled(now) {
            self.apply(Action::Seek(t));
        }
        if self
            .seek_wheel
            .landed(now, self.audio.status.position_smooth().as_secs_f32())
        {
            self.seek_wheel_drop();
        }
        if let Some(wait) = self.seek_wheel.wait(now) {
            ctx.request_repaint_after_secs(wait);
        }
    }
}

#[cfg(test)]
mod tests;
