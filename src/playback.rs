use super::*;
use cpal::{
    FromSample, SampleFormat, SizedSample, Stream,
    traits::{DeviceTrait, HostTrait, StreamTrait},
};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};

pub(super) struct Clip {
    samples: Vec<i16>,
    peaks: Vec<f32>,
    rate: u32,
}

impl Clip {
    pub(super) fn decode(bytes: &[u8]) -> Option<Self> {
        if bytes.starts_with(b"OggS") {
            return Self::from_samples(element_native::decode_opus(bytes)?, 48000);
        }
        if bytes.get(12..20)? != b"fmt \x10\0\0\0" || bytes.get(36..40)? != b"data" {
            return None;
        }
        let rate = u32::from_le_bytes(bytes.get(24..28)?.try_into().ok()?);
        if !(8000..=192000).contains(&rate)
            || bytes.get(20..24)? != [1, 0, 1, 0]
            || bytes.get(32..36)? != [2, 0, 16, 0]
        {
            return None;
        }
        let len = u32::from_le_bytes(bytes.get(40..44)?.try_into().ok()?) as usize;
        if len == 0
            || !len.is_multiple_of(2)
            || len > rate as usize * 602
            || len != bytes.len() - 44
        {
            return None;
        }
        let wav = hound::WavReader::new(bytes).ok()?;
        let samples = wav
            .into_samples::<i16>()
            .collect::<Result<Vec<_>, _>>()
            .ok()?;
        Self::from_samples(samples, rate)
    }

    pub(super) fn from_samples(samples: Vec<i16>, rate: u32) -> Option<Self> {
        if samples.is_empty() {
            return None;
        }
        let peaks = samples
            .chunks(samples.len().div_ceil(48))
            .map(|chunk| chunk.iter().map(|s| s.unsigned_abs()).max().unwrap_or(0) as f32 / 32768.)
            .collect();
        Some(Self {
            samples,
            rate,
            peaks,
        })
    }

    fn sample(&self, pos: f64) -> f32 {
        let i = pos as usize;
        let Some(&a) = self.samples.get(i) else {
            return 0.;
        };
        let b = self.samples.get(i + 1).copied().unwrap_or(a);
        (a as f32 + (b as f32 - a as f32) * pos.fract() as f32) / 32768.
    }
}

#[derive(Default)]
struct Progress {
    speed: AtomicUsize,
    position: AtomicUsize,
    seek: AtomicUsize,
    failed: AtomicBool,
}

impl Progress {
    // Zero means no pending seek. Offset by one so the first bar restarts playback.
    fn seek_to(&self, sample: usize) {
        self.seek.store(sample + 1, Relaxed);
    }

    fn displayed_position(&self) -> usize {
        self.seek
            .load(Relaxed)
            .checked_sub(1)
            .unwrap_or_else(|| self.position.load(Relaxed))
    }
}

fn output<T: SizedSample + FromSample<f32>>(
    device: &cpal::Device,
    config: &cpal::SupportedStreamConfig,
    clip: Clip,
    state: Arc<Progress>,
) -> Result<Stream, ChatError> {
    let ratio = clip.rate as f64 / config.sample_rate().0 as f64;
    let channels = config.channels() as usize;
    let mut pos = 0.;
    let errors = state.clone();
    device
        .build_output_stream(
            &config.config(),
            move |out: &mut [T], _| {
                if let Some(target) = state.seek.swap(0, Relaxed).checked_sub(1) {
                    pos = target as f64;
                }
                let step = ratio * (1. + state.speed.load(Relaxed) as f64 * 0.5);
                for frame in out.chunks_exact_mut(channels) {
                    frame.fill(T::from_sample(clip.sample(pos)));
                    pos += step;
                }
                state.position.store(pos as usize, Relaxed);
            },
            move |_| errors.failed.store(true, Relaxed),
            None,
        )
        .map_err(|_| ChatError::Attachment)
}

pub(super) struct Player {
    pub(super) event: String,
    stream: Stream,
    progress: Arc<Progress>,
    rate: usize,
    length: usize,
    peaks: Vec<f32>,
    paused: bool,
    scrubbing: bool,
    _timer: Task<()>,
}

impl Messenger {
    pub(super) fn play_voice(
        &mut self,
        event: String,
        mut clip: Clip,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), ChatError> {
        let device = cpal::default_host()
            .default_output_device()
            .ok_or(ChatError::Attachment)?;
        let config = device
            .default_output_config()
            .map_err(|_| ChatError::Attachment)?;
        if config.channels() == 0 || config.sample_rate().0 == 0 {
            return Err(ChatError::Attachment);
        }
        let length = clip.samples.len();
        let rate = clip.rate as usize;
        let peaks = std::mem::take(&mut clip.peaks);
        let progress = Arc::new(Progress::default());
        let stream = match config.sample_format() {
            SampleFormat::F32 => output::<f32>(&device, &config, clip, progress.clone()),
            SampleFormat::I16 => output::<i16>(&device, &config, clip, progress.clone()),
            SampleFormat::U16 => output::<u16>(&device, &config, clip, progress.clone()),
            SampleFormat::I32 => output::<i32>(&device, &config, clip, progress.clone()),
            _ => Err(ChatError::Attachment),
        }?;
        stream.play().map_err(|_| ChatError::Attachment)?;
        let _timer = cx.spawn_in(w, async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(60))
                    .await;
                if !matches!(
                    this.update_in(cx, |v, _, cx| {
                        let Some(p) = &v.player else { return false };
                        if p.progress.failed.load(Relaxed) {
                            v.error = Some(ChatError::Attachment);
                            v.player = None;
                        } else if p.progress.displayed_position() >= p.length {
                            v.player = None;
                        } else if p.paused {
                            return true;
                        }
                        cx.notify();
                        v.player.is_some()
                    }),
                    Ok(true)
                ) {
                    break;
                }
            }
        });
        self.player = Some(Player {
            event,
            stream,
            progress,
            rate,
            length,
            peaks,
            paused: false,
            scrubbing: false,
            _timer,
        });
        Ok(())
    }

    pub(super) fn voice_action(&self, event: &str) -> (&'static [u8], &'static str) {
        match self.player.as_ref().filter(|p| p.event == event) {
            Some(p) if p.paused => (include_bytes!("icons/play.svg"), tr::resume()),
            Some(_) => (include_bytes!("icons/pause.svg"), tr::pause()),
            None => (include_bytes!("icons/play.svg"), tr::play()),
        }
    }

    pub(super) fn toggle_playback(&mut self, cx: &mut Context<Self>) {
        let Some(p) = &mut self.player else { return };
        let result = if p.paused {
            p.stream.play().is_ok()
        } else {
            p.stream.pause().is_ok()
        };
        if result {
            p.paused = !p.paused;
        } else {
            self.error = Some(ChatError::Attachment);
            self.player = None;
        }
        cx.notify();
    }

    pub(super) fn voice_bar(&self, cx: &Context<Self>) -> Option<Div> {
        let p = self.player.as_ref()?;
        let (icon, label) = self.voice_action(&p.event);
        let pos = p.progress.displayed_position().min(p.length);
        let duration = |n: usize| format!("{}:{:02}", n / p.rate / 60, n / p.rate % 60);
        let speed = p.progress.speed.load(Relaxed);
        let sender = self
            .posts
            .iter()
            .find(|post| post.id == p.event)
            .map(|post| self.sender_name(&post.sender));
        let target_event = p.event.clone();
        Some(
            div()
                .flex()
                .items_center()
                .gap_2()
                .px_3()
                .py_2()
                .bg(tone(0xffffff))
                .border_b_1()
                .border_color(tone(0xe6ecf2))
                .child(
                    view::tool("pause-voice", icon, label)
                        .on_click(cx.listener(|v, _, _, cx| v.toggle_playback(cx))),
                )
                .when_some(sender, |d, name| {
                    d.child(
                        div()
                            .id("voice-sender")
                            .cursor_pointer()
                            .max_w(px(120.))
                            .truncate()
                            .text_xs()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(tone(0x146fc8))
                            .child(name)
                            .on_click(cx.listener(move |v, _, w, cx| {
                                v.jump_to_event(target_event.clone(), w, cx);
                            })),
                    )
                })
                .child(
                    div()
                        .flex()
                        .flex_1()
                        .min_w_0()
                        .max_w(px(280.))
                        .items_center()
                        .on_mouse_up(
                            MouseButton::Left,
                            cx.listener(|v, _, _, _| {
                                if let Some(player) = &mut v.player {
                                    player.scrubbing = false;
                                }
                            }),
                        )
                        .on_mouse_up_out(
                            MouseButton::Left,
                            cx.listener(|v, _, _, _| {
                                if let Some(player) = &mut v.player {
                                    player.scrubbing = false;
                                }
                            }),
                        )
                        .children(p.peaks.iter().enumerate().map(|(i, peak)| {
                            let target = i * p.length.div_ceil(48);
                            div()
                                .id(("voice-seek", i))
                                .cursor_pointer()
                                .flex()
                                .items_center()
                                .h(px(32.))
                                .flex_1()
                                .px(px(0.5))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |v, _, _, cx| {
                                        if let Some(player) = &mut v.player {
                                            player.scrubbing = true;
                                            player
                                                .progress
                                                .seek_to(target.min(player.length - 1));
                                            cx.notify();
                                        }
                                    }),
                                )
                                .on_mouse_move(cx.listener(move |v, e: &MouseMoveEvent, _, cx| {
                                    if let Some(player) = &mut v.player {
                                        if player.scrubbing
                                            && e.pressed_button == Some(MouseButton::Left)
                                        {
                                            player
                                                .progress
                                                .seek_to(target.min(player.length - 1));
                                            cx.notify();
                                        } else if e.pressed_button != Some(MouseButton::Left) {
                                            player.scrubbing = false;
                                        }
                                    }
                                }))
                                .child(
                                    div()
                                        .w_full()
                                        .rounded_full()
                                        .h(px(3. + peak.sqrt() * 25.))
                                        .bg(tone(if target < pos { 0x2484e8 } else { 0xabc7de })),
                                )
                        })),
                )
                .child(
                    div()
                        .min_w(px(74.))
                        .flex_none()
                        .text_right()
                        .text_sm()
                        .text_color(tone(0x536980))
                        .child(format!("{} / {}", duration(pos), duration(p.length))),
                )
                .child(
                    Button::new("voice-speed")
                        .compact()
                        .w(px(40.))
                        .label(["1×", "1.5×", "2×"][speed])
                        .on_click(cx.listener(|v, _, _, cx| {
                            if let Some(p) = &v.player {
                                let s = &p.progress.speed;
                                s.store((s.load(Relaxed) + 1) % 3, Relaxed);
                                cx.notify();
                            }
                        })),
                )
                .child(
                    view::tool("stop-voice", include_bytes!("icons/x.svg"), tr::stop()).on_click(
                        cx.listener(|v, _, _, cx| {
                            v.player = None;
                            cx.notify();
                        }),
                    ),
                ),
        )
    }
}
#[cfg(test)]
mod tests {
    use super::{Clip, Progress};

    #[test]
    fn paused_seek_displays_latest_target_including_zero() {
        let p = Progress::default();
        p.position.store(24000, super::Relaxed);
        assert_eq!(p.displayed_position(), 24000);
        p.seek_to(48000);
        assert_eq!(p.displayed_position(), 48000);
        p.seek_to(0);
        assert_eq!(p.displayed_position(), 0);
    }

    #[test]
    fn opus_trims_encoder_delay_and_padding_and_rejects_corruption() {
        // 100 ms of 440 Hz, encoded with ffmpeg's libopus at 24 kb/s.
        let bytes = include_bytes!("../tests/fixtures/tone.ogg");
        assert!(Clip::decode(&bytes[..bytes.len() - 1]).is_none());
        let mut bad = *bytes;
        bad[bytes.len() - 1] ^= 1;
        assert!(Clip::decode(&bad).is_none());
        let clip = Clip::decode(bytes).unwrap();
        assert_eq!((clip.rate, clip.samples.len()), (48000, 4800));
        assert!(clip.peaks.iter().any(|&v| v > 0.05));
    }

    #[test]
    fn native_voice_round_trip_rejects_truncation_and_invalid_rate() {
        let samples = [0, 16384, -16384, 32767].repeat(400);
        let (mut wav, _, _) = crate::voice::encode(&samples, 16000).unwrap();
        let clip = Clip::decode(&wav).unwrap();
        assert_eq!(clip.samples, samples);
        assert_eq!(clip.peaks.len(), 48);
        assert_eq!(clip.rate, 16000);
        assert!(Clip::decode(&wav[..wav.len() - 1]).is_none());
        wav[24..28].fill(0);
        assert!(Clip::decode(&wav).is_none());
    }
}
