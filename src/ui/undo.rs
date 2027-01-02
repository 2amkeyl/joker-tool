use crate::model::Target;

use super::{App, queue};

pub enum Undo {
    Queue(queue::Saved),
}

impl App {
    pub(super) fn toast_undo(&mut self, msg: impl Into<String>, undo: Undo) {
        self.toast = None;
        self.settle();
        self.toast = Some((msg.into(), -1.0));
        self.undo = Some(undo);
    }

    pub(super) fn settle(&mut self) {
        self.undo = None;
    }

    pub(super) fn settle_now(&mut self) {
        if self.undo.is_some() {
            self.toast = None;
        }
        self.settle();
    }

    pub(super) fn undo(&mut self) {
        let Some(undo) = self.undo.take() else { return };
        match undo {
            Undo::Queue(saved) => {
                let source = &self.queue_source;
                let Some(go_on) = self.queue.restore(
                    saved,
                    |id| matches!(source, Some(Target::Playlist(p)) if p == id),
                ) else {
                    return self.toast(crate::tr!("status-queue-changed"));
                };

                let live = self.queue.fill.as_ref().is_some_and(|f| {
                    self.receiving(&f.id) && self.opened(&f.id).is_some_and(|o| o.load == f.load)
                });
                if !live {
                    self.queue.fill = None;
                }
                self.toast = None;
                if go_on {
                    self.next();
                } else {
                    self.prefetch_next();
                }
            }
        }
    }
}
