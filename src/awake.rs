use std::time::Duration;

use crossbeam_channel::{Receiver, RecvTimeoutError, Sender};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Keep {
    Nothing,

    System,

    Display,
}

impl Keep {
    pub fn of(playing: bool, screen_on: bool) -> Self {
        match (playing, screen_on) {
            (false, _) => Self::Nothing,
            (true, false) => Self::System,
            (true, true) => Self::Display,
        }
    }
}

const GRACE: Duration = Duration::from_secs(3);

pub struct Awake {
    tx: Sender<Keep>,
    sent: Keep,
}

impl Awake {
    pub fn spawn() -> Option<Self> {
        let (tx, rx) = crossbeam_channel::unbounded();
        std::thread::Builder::new()
            .name("awake".into())
            .spawn(move || {
                #[allow(clippy::default_constructed_unit_structs)]
                let mut hold = os::Hold::default();
                run(&rx, GRACE, |keep| hold.set(keep));
            })
            .ok()?;
        Some(Self {
            tx,
            sent: Keep::Nothing,
        })
    }

    pub fn set(&mut self, keep: Keep) {
        if keep != self.sent {
            self.sent = keep;
            let _ = self.tx.send(keep);
        }
    }
}

fn run(rx: &Receiver<Keep>, grace: Duration, mut apply: impl FnMut(Keep)) {
    let mut held = Keep::Nothing;
    while let Ok(mut want) = rx.recv() {
        while want < held {
            match rx.recv_timeout(grace) {
                Ok(k) => want = k,
                Err(RecvTimeoutError::Timeout) => break,
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
        if want != held {
            log::debug!("keep awake: {want:?}");
            apply(want);
            held = want;
        }
    }
}

mod os {
    use super::Keep;
    use windows::Win32::System::Power::{
        ES_CONTINUOUS, ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED, SetThreadExecutionState,
    };

    #[derive(Default)]
    pub struct Hold;

    impl Hold {
        pub fn set(&mut self, keep: Keep) {
            let flags = match keep {
                Keep::Nothing => ES_CONTINUOUS,
                Keep::System => ES_CONTINUOUS | ES_SYSTEM_REQUIRED,
                Keep::Display => ES_CONTINUOUS | ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED,
            };
            if unsafe { SetThreadExecutionState(flags) }.0 == 0 {
                log::warn!("keep awake: SetThreadExecutionState failed");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GRACE_MS: u64 = 200;
    const SHORT: u64 = 10;
    const LONG: u64 = 600;

    fn applied(sends: &[(Keep, u64)]) -> Vec<Keep> {
        let (tx, rx) = crossbeam_channel::unbounded();
        let sends = sends.to_vec();
        let sender = std::thread::spawn(move || {
            for (k, wait) in sends {
                std::thread::sleep(Duration::from_millis(wait));
                tx.send(k).unwrap();
            }

            std::thread::sleep(Duration::from_millis(LONG));
        });
        let mut got = vec![];
        run(&rx, Duration::from_millis(GRACE_MS), |k| got.push(k));
        sender.join().unwrap();
        got
    }

    #[test]
    fn playing_keeps_it_awake() {
        assert_eq!(Keep::of(false, false), Keep::Nothing);
        assert_eq!(Keep::of(true, false), Keep::System);
        assert_eq!(Keep::of(true, true), Keep::Display);
        assert_eq!(Keep::of(false, true), Keep::Nothing);
    }

    #[test]
    fn a_step_up_is_taken_at_once_and_a_step_down_once_it_lasts() {
        use Keep::*;
        assert_eq!(
            applied(&[(System, 0), (Display, 0), (System, LONG), (Nothing, LONG)]),
            [System, Display, System, Nothing]
        );

        assert_eq!(
            applied(&[(System, 0), (Nothing, SHORT), (System, SHORT)]),
            [System]
        );

        assert_eq!(
            applied(&[
                (Display, 0),
                (System, SHORT),
                (Display, SHORT),
                (Nothing, SHORT)
            ]),
            [Display, Nothing]
        );
    }
}
