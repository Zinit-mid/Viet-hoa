use crate::{Config, ExtractError, TARGET_DURATION_SEC};
use std::{collections::VecDeque, f64::consts::TAU};

#[derive(Clone, Copy)]
pub(crate) struct Sample {
    pub audio: f32,
    pub clipped: bool,
}

struct Frame {
    start: u64,
    samples: Vec<Sample>,
    speech: bool,
    dbfs: f64,
    clipped: usize,
}

impl Frame {
    fn end(&self) -> u64 {
        self.start + self.samples.len() as u64
    }
}

pub(crate) struct Metrics {
    pub score: f64,
    pub speech_ratio: f64,
    pub speech_dbfs: f64,
    pub clipping_ratio: f64,
}

pub(crate) struct BestWindow {
    pub start: u64,
    pub samples: Vec<f32>,
    pub metrics: Metrics,
}

pub(crate) struct Scanner {
    frames: VecDeque<Frame>,
    speech: SpeechDetector,
    rate: u32,
    target: u64,
    step: u64,
    seen: u64,
    next_start: u64,
    best: Option<BestWindow>,
    peak: f32,
}

impl Scanner {
    pub fn new(config: &Config) -> Self {
        let rate = config.sample_rate;
        Self {
            frames: VecDeque::new(),
            speech: SpeechDetector::new(rate),
            rate,
            target: u64::from(rate) * u64::from(TARGET_DURATION_SEC),
            step: (config.step.as_secs_f64() * f64::from(rate)).round() as u64,
            seen: 0,
            next_start: 0,
            best: None,
            peak: 0.0,
        }
    }

    pub fn push(&mut self, samples: Vec<Sample>, raw_peak: f32) {
        if samples.is_empty() {
            return;
        }
        self.peak = self.peak.max(raw_peak);
        let (speech, dbfs) = self.speech.measure(&samples);
        let clipped = samples.iter().filter(|sample| sample.clipped).count();
        let start = self.seen;
        self.seen += samples.len() as u64;
        self.frames.push_back(Frame {
            start,
            samples,
            speech,
            dbfs,
            clipped,
        });

        while self.next_start + self.target <= self.seen {
            self.consider(self.next_start, self.target);
            self.next_start += self.step;
        }
        let tail = self.seen.saturating_sub(self.target);
        while self.frames.front().is_some_and(|frame| frame.end() <= tail) {
            self.frames.pop_front();
        }
    }

    pub fn finish(mut self) -> Result<BestWindow, ExtractError> {
        if self.seen == 0 {
            return Err(ExtractError::EmptyAudio);
        }
        if self.peak <= 0.00001 {
            return Err(ExtractError::Silence);
        }
        let duration = self.seen.min(self.target);
        let tail = self.seen - duration;
        // The last candidate may fall between two configured steps.
        if self.seen < self.target || tail % self.step != 0 {
            self.consider(tail, duration);
        }
        let mut best = self.best.ok_or(ExtractError::NoSpeech)?;
        best.metrics.score = best.metrics.score.clamp(0.0, 100.0);
        Ok(best)
    }

    fn consider(&mut self, start: u64, duration: u64) {
        let end = start + duration;
        let Some(metrics) = score(&self.frames, start, end, self.rate) else {
            return;
        };
        if self
            .best
            .as_ref()
            .is_some_and(|old| old.metrics.score >= metrics.score)
        {
            return;
        }
        let mut samples = Vec::with_capacity(duration as usize);
        for frame in &self.frames {
            if let Some(slice) = overlap(frame, start, end) {
                samples.extend(slice.iter().map(|sample| sample.audio));
            }
        }
        self.best = Some(BestWindow {
            start,
            samples,
            metrics,
        });
    }
}

fn overlap(frame: &Frame, start: u64, end: u64) -> Option<&[Sample]> {
    let from = start.max(frame.start);
    let to = end.min(frame.end());
    (from < to).then(|| &frame.samples[(from - frame.start) as usize..(to - frame.start) as usize])
}

fn score(frames: &VecDeque<Frame>, start: u64, end: u64, rate: u32) -> Option<Metrics> {
    let mut voiced = 0;
    let mut clipped = 0;
    let mut gap = 0;
    let mut longest_gap = 0;
    let mut db_sum = 0.0;
    let mut db_squared = 0.0;
    let mut power = 0.0;
    for frame in frames {
        let Some(slice) = overlap(frame, start, end) else {
            continue;
        };
        let len = slice.len();
        clipped += if len == frame.samples.len() {
            frame.clipped
        } else {
            slice.iter().filter(|sample| sample.clipped).count()
        };
        if frame.speech {
            voiced += len;
            gap = 0;
            let db = frame.dbfs;
            db_sum += db * len as f64;
            db_squared += db * db * len as f64;
            power += 10.0_f64.powf(db / 10.0) * len as f64;
        } else {
            gap += len;
            longest_gap = longest_gap.max(gap);
        }
    }
    let duration = (end - start) as f64;
    let min_voiced = (0.12 * f64::from(rate)).min(duration * 0.5);
    if voiced == 0 || (voiced as f64) < min_voiced {
        return None;
    }
    let voiced = voiced as f64;
    let speech_ratio = voiced / duration;
    let speech_dbfs = 10.0 * (power / voiced).log10();
    let mean_db = db_sum / voiced;
    let dynamics = (db_squared / voiced - mean_db * mean_db).max(0.0).sqrt();
    let clipping_ratio = clipped as f64 / duration;
    let clip_penalty = if clipped > 0 {
        8.0 + (6_000.0 * clipping_ratio).min(70.0)
    } else {
        0.0
    };
    let quiet = ((speech_dbfs + 38.0) / 16.0).clamp(0.0, 1.0);
    let loud = ((-5.0 - speech_dbfs) / 9.0).clamp(0.0, 1.0);
    let stability = (1.0 - (dynamics - 5.0).max(0.0) / 12.0).clamp(0.0, 1.0);
    let gap_penalty = 36.0 * (longest_gap as f64 / duration).sqrt();
    Some(Metrics {
        score: 68.0 * speech_ratio + 20.0 * quiet.min(loud) + 12.0 * stability
            - gap_penalty
            - clip_penalty,
        speech_ratio,
        speech_dbfs,
        clipping_ratio,
    })
}

struct SpeechDetector {
    highpass: Biquad,
    lowpass: Biquad,
    rate: f64,
}

impl SpeechDetector {
    fn new(rate: u32) -> Self {
        let rate = f64::from(rate);
        Self {
            highpass: Biquad::new(rate, 115.0, true),
            lowpass: Biquad::new(rate, 3_400.0, false),
            rate,
        }
    }

    fn measure(&mut self, samples: &[Sample]) -> (bool, f64) {
        let mut energy = 0.0;
        let mut band_energy = 0.0;
        let mut peak: f64 = 0.0;
        let mut previous = 0.0_f64;
        let mut crossing = None;
        let mut count = 0;
        let mut sum = 0.0;
        let mut squares = 0.0;
        for (index, sample) in samples.iter().enumerate() {
            let input = f64::from(sample.audio);
            energy += input * input;
            let band = self.lowpass.filter(self.highpass.filter(input));
            band_energy += band * band;
            peak = peak.max(band.abs());
            if index > 0 && band.is_sign_negative() != previous.is_sign_negative() {
                if let Some(last) = crossing {
                    let interval = (index - last) as f64;
                    sum += interval;
                    squares += interval * interval;
                    count += 1;
                }
                crossing = Some(index);
            }
            previous = band;
        }
        let len = samples.len() as f64;
        let rms = (band_energy / len).sqrt();
        let raw_db = 10.0 * (energy / len).max(1e-12).log10();
        let mean_interval = sum / f64::from(count.max(1));
        let interval_std = (squares / f64::from(count.max(1)) - mean_interval * mean_interval)
            .max(0.0)
            .sqrt();
        let crest = peak / rms.max(1e-12);
        let zcr_hz = f64::from(count) * self.rate / len / 2.0;
        let resembles_tone = crest < 1.65 && interval_std < 0.16 * mean_interval;
        let speech = rms >= 0.0025
            && band_energy >= 0.28 * energy
            && (55.0..=2_400.0).contains(&zcr_hz)
            && !resembles_tone;
        (speech, raw_db)
    }
}

struct Biquad {
    b: [f64; 3],
    a: [f64; 2],
    state: [f64; 2],
}

impl Biquad {
    fn new(rate: f64, hz: f64, highpass: bool) -> Self {
        let angle = TAU * hz / rate;
        let cos = angle.cos();
        let alpha = angle.sin() / 2.0_f64.sqrt();
        let normalizer = 1.0 + alpha;
        let (side, center) = if highpass {
            ((1.0 + cos) / 2.0, -(1.0 + cos))
        } else {
            ((1.0 - cos) / 2.0, 1.0 - cos)
        };
        Self {
            b: [side / normalizer, center / normalizer, side / normalizer],
            a: [-2.0 * cos / normalizer, (1.0 - alpha) / normalizer],
            state: [0.0; 2],
        }
    }

    fn filter(&mut self, input: f64) -> f64 {
        let output = self.b[0] * input + self.state[0];
        self.state[0] = self.b[1] * input - self.a[0] * output + self.state[1];
        self.state[1] = self.b[2] * input - self.a[1] * output;
        output
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frames(speech: &[bool], dbfs: f64, clipped: bool) -> VecDeque<Frame> {
        speech
            .iter()
            .enumerate()
            .map(|(index, &speech)| Frame {
                start: index as u64 * 1_000,
                samples: vec![
                    Sample {
                        audio: 0.12,
                        clipped
                    };
                    1_000
                ],
                speech,
                dbfs,
                clipped: if clipped { 1_000 } else { 0 },
            })
            .collect()
    }

    #[test]
    fn values_continuity_rms_and_clipping() {
        let clustered = [true, true, true, true, false, false, false, false];
        let spread = [true, false, true, false, true, false, true, false];
        let score_for = |pattern, db, clipped| {
            score(&frames(pattern, db, clipped), 0, 8_000, 1_000).map(|m| m.score)
        };
        assert!(score_for(&spread, -22.0, false) > score_for(&clustered, -22.0, false));
        assert!(score_for(&spread, -22.0, false) > score_for(&spread, -39.0, false));
        assert!(score_for(&spread, -22.0, false) > score_for(&spread, -22.0, true));
        assert!(score_for(&[false; 8], -70.0, false).is_none());
    }

    #[test]
    fn favors_stable_energy_and_counts_partial_frame_clipping() {
        let stable = frames(&[true; 8], -22.0, false);
        let mut unstable = frames(&[true; 8], -22.0, false);
        for (index, frame) in unstable.iter_mut().enumerate() {
            frame.dbfs = if index % 2 == 0 { -36.0 } else { -8.0 };
        }
        let rank = |input| score(input, 0, 8_000, 1000).map(|m| m.score);
        assert!(rank(&stable) > rank(&unstable));
        unstable[0].samples[0].clipped = true;
        unstable[0].clipped = 1;
        assert_eq!(
            score(&unstable, 1, 8_000, 1_000).map(|m| m.clipping_ratio),
            Some(0.0)
        );
    }

    #[test]
    fn exact_window_at_an_off_grid_end_and_bounded_buffer() -> Result<(), ExtractError> {
        let config = Config {
            sample_rate: 8_000,
            step: std::time::Duration::from_secs(7),
            ..Config::default()
        };
        let rate = config.sample_rate;
        let mut scan = Scanner::new(&config);
        let total = rate * 11 + 47;
        for start in (0..total).step_by(320) {
            let input = (start..(start + 320).min(total))
                .map(|sample| {
                    let t = f64::from(sample) / f64::from(rate);
                    let f = TAU * 143.0 * t;
                    let audio = if t < 3.0 {
                        0.0
                    } else {
                        (0.16 * f.sin() + 0.08 * (3.0 * f).sin() + 0.065 * (7.0 * f).sin()) as f32
                    };
                    Sample {
                        audio,
                        clipped: false,
                    }
                })
                .collect();
            scan.push(input, 0.3);
            assert!(scan.frames.len() <= 201);
        }
        let selected = scan.finish()?;
        assert_eq!(selected.samples.len(), 64_000);
        assert_eq!(selected.start, u64::from(total - 64_000));
        assert!(selected.metrics.speech_ratio > 0.98);
        Ok(())
    }
}
