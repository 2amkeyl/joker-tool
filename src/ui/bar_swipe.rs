use egui::{Event, Pos2, Rect, TouchPhase};

use super::{Action, App};

const DISTANCE: f32 = 40.0;

const STEEP: f32 = 1.5;

const LONGEST: f64 = 1.0;

#[derive(Clone, Copy, Default)]
struct Swipe {
    start: Option<(Pos2, f64)>,
    taken: bool,
}

impl Swipe {
    fn feed(&mut self, events: &[Event], bar: Rect, now: f64, dragging: bool) -> Option<bool> {
        if self.start.is_some() && dragging {
            self.taken = true;
        }
        let mut swiped = None;
        for e in events {
            let Event::Touch { phase, pos, .. } = e else {
                continue;
            };
            match phase {
                TouchPhase::Start => {
                    *self = Self {
                        start: bar.contains(*pos).then_some((*pos, now)),
                        taken: false,
                    }
                }
                TouchPhase::Move => {}
                TouchPhase::End => {
                    if let Some((from, at)) = self.start.take()
                        && !self.taken
                        && now - at <= LONGEST
                    {
                        let d = *pos - from;
                        if d.y.abs() >= DISTANCE && d.y.abs() >= STEEP * d.x.abs() {
                            swiped = Some(d.y < 0.0);
                        }
                    }
                }
                TouchPhase::Cancel => self.start = None,
            }
        }

        if self.start.is_some() && dragging {
            self.taken = true;
        }
        swiped
    }
}

pub(super) fn swipe(
    app: &mut App,
    ctx: &egui::Context,
    area: Rect,
    key: &str,
    under: Option<egui::Id>,
) {
    let id = egui::Id::unique(("swipe", key));
    let (events, now) = ctx.input(|i| (i.events.clone(), i.time));
    let dragging = ctx.dragged_id().is_some_and(|d| Some(d) != under);
    if !events.iter().any(|e| matches!(e, Event::Touch { .. }))
        && ctx
            .data(|d| d.get_temp::<Swipe>(id))
            .is_none_or(|s| s.start.is_none())
    {
        return;
    }
    let mut swipe: Swipe = ctx.data(|d| d.get_temp(id)).unwrap_or_default();
    let swiped = swipe.feed(&events, area, now, dragging);
    ctx.data_mut(|d| d.insert_temp(id, swipe));
    match swiped {
        Some(true) if !app.np_open && app.current().is_some() => {
            app.actions.push(Action::OpenNowPlaying(true))
        }
        Some(false) if app.np_open => app.actions.push(Action::OpenNowPlaying(false)),
        _ => {}
    }
}

#[cfg(test)]
mod tests;
