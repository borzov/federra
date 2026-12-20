use cpal::{
    FromSample, Sample, SampleFormat, SizedSample, Stream,
    traits::{DeviceTrait, HostTrait, StreamTrait},
};
use element_native::ChatError;
use std::sync::{Arc, Mutex};

pub(super) struct Recording {
    stream: Option<Stream>,
    samples: Arc<Mutex<Option<Vec<i16>>>>,
    rate: u32,
    pub started: std::time::Instant,
}

type Clip = (Vec<u8>, u64, Vec<f32>);

impl Recording {
    pub fn start() -> Result<Self, ChatError> {
        let device = cpal::default_host()
            .default_input_device()
            .ok_or(ChatError::Microphone)?;
        let config = device
            .default_input_config()
            .map_err(|_| ChatError::Microphone)?;
        let rate = config.sample_rate().0;
        if rate == 0 || rate > 192000 || config.channels() == 0 {
            return Err(ChatError::Microphone);
        }
        let samples = Arc::new(Mutex::new(Some(Vec::with_capacity(rate as usize * 10))));
        let stream = match config.sample_format() {
            SampleFormat::F32 => capture::<f32>(&device, &config, samples.clone()),
            SampleFormat::I16 => capture::<i16>(&device, &config, samples.clone()),
            SampleFormat::U16 => capture::<u16>(&device, &config, samples.clone()),
            SampleFormat::I32 => capture::<i32>(&device, &config, samples.clone()),
            _ => return Err(ChatError::Microphone),
        }?;
        stream.play().map_err(|_| ChatError::Microphone)?;
        Ok(Self {
            stream: Some(stream),
            samples,
            rate,
            started: std::time::Instant::now(),
        })
    }
    pub fn seconds(&self) -> u64 {
        300.min(12_000_000 / self.rate as u64)
    }
    pub fn stop(&mut self) {
        self.stream = None
    }
    pub fn active(&self) -> bool {
        self.stream.is_some()
    }

    pub fn elapsed_seconds(&self) -> u64 {
        if self.active() {
            return self.started.elapsed().as_secs().min(self.seconds());
        }
        self.samples
            .lock()
            .ok()
            .and_then(|s| s.as_ref().map(|data| data.len() as u64 / self.rate as u64))
            .unwrap_or_default()
    }

    pub fn snapshot(&mut self) -> Result<(Vec<i16>, u32), ChatError> {
        self.stop();
        let data = self
            .samples
            .lock()
            .map_err(|_| ChatError::Microphone)?
            .clone()
            .ok_or(ChatError::Microphone)?;
        Ok((data, self.rate))
    }
}

fn capture<T: SizedSample + Sample>(
    device: &cpal::Device,
    config: &cpal::SupportedStreamConfig,
    samples: Arc<Mutex<Option<Vec<i16>>>>,
) -> Result<Stream, ChatError>
where
    i16: FromSample<T>,
{
    let channels = config.channels() as usize;
    let limit = (config.sample_rate().0 as usize * 300).min(12_000_000);
    let errors = samples.clone();
    device
        .build_input_stream(
            &config.config(),
            move |data: &[T], _| {
                if let Ok(mut guard) = samples.lock()
                    && let Some(buf) = guard.as_mut()
                {
                    let count = limit - buf.len();
                    buf.extend(
                        data.chunks_exact(channels)
                            .take(count)
                            .map(|frame| i16::from_sample(frame[0])),
                    );
                }
            },
            move |_| {
                if let Ok(mut data) = errors.lock() {
                    *data = None
                }
            },
            None,
        )
        .map_err(|_| ChatError::Microphone)
}

pub(super) fn encode(samples: &[i16], rate: u32) -> Result<Clip, ChatError> {
    let ms = samples.len() as u64 * 1000 / u64::from(rate);
    if ms == 0 {
        return Err(ChatError::Microphone);
    }
    let wav = element_native::encode_wav(samples, rate).map_err(|_| ChatError::Microphone)?;
    let peaks = samples
        .chunks(samples.len().div_ceil(100))
        .map(|chunk| chunk.iter().map(|s| s.unsigned_abs()).max().unwrap_or(0) as f32 / 32768.)
        .collect();
    Ok((wav, ms, peaks))
}
#[cfg(test)]
mod tests {
    use super::encode;
    #[test]
    fn stopped_recording_can_be_reviewed_then_retried() {
        let mut mic = super::Recording {
            stream: None,
            samples: std::sync::Arc::new(std::sync::Mutex::new(Some(vec![4; 16000]))),
            rate: 16000,
            started: std::time::Instant::now(),
        };
        assert_eq!(mic.elapsed_seconds(), 1);
        assert_eq!(mic.snapshot().unwrap(), mic.snapshot().unwrap());
    }
    #[test]
    fn wav_has_playable_header_duration_and_bounded_peaks() {
        let (bytes, ms, peaks) = encode(&[i16::MIN; 16000], 16000).unwrap();
        assert_eq!(ms, 1000);
        assert!(peaks.len() <= 100 && peaks.iter().all(|v| *v == 1.0));
        let wav = hound::WavReader::new(bytes.as_slice()).unwrap();
        assert_eq!(wav.duration(), 16000);
        assert_eq!(wav.spec().channels, 1);
        assert!(encode(&[], 16000).is_err());
    }
}
