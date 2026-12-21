use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use super::Problem;

pub enum Event {
    Rate(u32),
    Audio(Vec<f32>),
    Failed(Problem),
}

pub type Tx = tokio::sync::mpsc::UnboundedSender<Event>;

pub fn record(stop: &AtomicBool, tx: &Tx) {
    if let Err(p) = run(stop, tx) {
        let _ = tx.send(Event::Failed(p));
    }
}

const TICK: Duration = Duration::from_millis(50);

fn run(stop: &AtomicBool, tx: &Tx) -> Result<(), Problem> {
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    use cpal::{FromSample, SampleFormat, SizedSample};

    let device = cpal::default_host()
        .default_output_device()
        .ok_or(Problem::NoDevice)?;

    let config = device
        .default_output_config()
        .map_err(|e| failed(e, Problem::NoDevice))?;

    if stop.load(Ordering::Relaxed) {
        return Ok(());
    }
    let channels = config.channels() as usize;
    let _ = tx.send(Event::Rate(config.sample_rate()));

    fn build<T: SizedSample>(
        device: &cpal::Device,
        config: cpal::StreamConfig,
        channels: usize,
        tx: &Tx,
    ) -> Result<cpal::Stream, cpal::Error>
    where
        f32: FromSample<T>,
    {
        let (tx, lost) = (tx.clone(), tx.clone());
        let audio = move |data: &[T], _: &_| {
            let _ = tx.send(Event::Audio(mono(data, channels)));
        };

        let err = move |e: cpal::Error| {
            use cpal::ErrorKind::{DeviceChanged, RealtimeDenied, Xrun};
            if !matches!(e.kind(), Xrun | RealtimeDenied | DeviceChanged) {
                log::warn!("recognize: capture: {e}");
                let _ = lost.send(Event::Failed(Problem::DeviceChanged));
            }
        };
        device.build_input_stream(config, audio, err, None)
    }
    let c = config.config();
    let stream = match config.sample_format() {
        SampleFormat::F32 => build::<f32>(&device, c, channels, tx),
        SampleFormat::I16 => build::<i16>(&device, c, channels, tx),
        SampleFormat::I32 => build::<i32>(&device, c, channels, tx),
        f => {
            log::warn!("recognize: can't record {f}");
            return Err(Problem::Unsupported);
        }
    }
    .map_err(|e| failed(e, Problem::Unsupported))?;
    stream.play().map_err(|e| failed(e, Problem::Unsupported))?;
    while !stop.load(Ordering::Relaxed) {
        std::thread::sleep(TICK);
    }
    Ok(())
}

fn failed(e: impl std::fmt::Display, p: Problem) -> Problem {
    log::warn!("recognize: capture: {e}");
    p
}

fn mono<T: Copy>(data: &[T], channels: usize) -> Vec<f32>
where
    f32: cpal::FromSample<T>,
{
    use cpal::FromSample;
    match channels {
        0 => Vec::new(),
        1 => data.iter().map(|&s| f32::from_sample_(s)).collect(),
        n => data
            .chunks_exact(n)
            .map(|f| (f32::from_sample_(f[0]) + f32::from_sample_(f[1])) / 2.0)
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore]
    fn records() {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let stop = std::sync::Arc::new(AtomicBool::new(false));
        let recording = stop.clone();
        let t = std::thread::spawn(move || record(&recording, &tx));
        std::thread::sleep(Duration::from_secs(1));
        stop.store(true, Ordering::Relaxed);
        t.join().unwrap();
        let (mut rate, mut samples) = (0, 0);
        while let Ok(e) = rx.try_recv() {
            match e {
                Event::Rate(r) => rate = r,
                Event::Audio(a) => samples += a.len(),
                Event::Failed(p) => panic!("{p:?}"),
            }
        }
        println!("{samples} samples at {rate} Hz");
        assert!(
            rate > 0 && samples as u32 > rate / 2,
            "{samples} samples at {rate} Hz"
        );
    }

    #[test]
    fn mono_is_the_front_pair() {
        let frames = [
            0.2f32, 0.4, 0.9, 0.9, 0.9, 0.9, -0.2, 0.0, 0.0, 0.0, 0.0, 0.0,
        ];
        let m = mono(&frames, 6);
        assert_eq!(m.len(), 2);
        assert!((m[0] - 0.3).abs() < 1e-6 && (m[1] + 0.1).abs() < 1e-6);
        assert_eq!(mono(&[0.5f32, -0.5], 1), vec![0.5, -0.5]);
        assert!((mono(&[i16::MIN, i16::MIN], 2)[0] + 1.0).abs() < 1e-6);
    }
}
