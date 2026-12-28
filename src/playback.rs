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
    pub(super) fn decode(bytes: Vec<u8>) -> Option<Self> {
        if bytes.starts_with(b"OggS") {
            return Self::from_samples(element_native::decode_opus(&bytes)?, 48000);
        }
        if bytes.get(4..8) == Some(b"ftyp") || bytes.starts_with(&[0x1a, 0x45, 0xdf, 0xa3]) {
            return Self::container(bytes);
        }
        let wav = hound::WavReader::new(bytes.as_slice()).ok()?;
        let spec = wav.spec();
        let rate = spec.sample_rate;
        if !(8000..=192000).contains(&rate)
            || !matches!(spec.channels, 1 | 2)
            || spec.bits_per_sample != 16
            || spec.sample_format != hound::SampleFormat::Int
            || wav.duration() > rate * 301
        {
            return None;
        }
        let mut samples = wav
            .into_samples::<i16>()
            .collect::<Result<Vec<_>, _>>()
            .ok()?;
        if spec.channels == 2 {
            for i in 0..samples.len() / 2 {
                samples[i] = ((samples[2 * i] as i32 + samples[2 * i + 1] as i32) / 2) as i16;
            }
            samples.truncate(samples.len() / 2);
        }
        Self::from_samples(samples, rate)
    }

    // iOS records AAC in M4A. Browsers can wrap Opus in WebM instead of Ogg.
    fn container(bytes: Vec<u8>) -> Option<Self> {
        use symphonia::core::{
            codecs::audio::well_known::{CODEC_ID_AAC, CODEC_ID_OPUS},
            formats::{TrackType, probe::Hint},
            io::MediaSourceStream,
        };
        use symphonia::default::{get_codecs, get_probe};
        let stream =
            MediaSourceStream::new(Box::new(std::io::Cursor::new(bytes)), Default::default());
        let mut reader = get_probe()
            .probe(&Hint::new(), stream, Default::default(), Default::default())
            .ok()?;
        let track = reader.default_track(TrackType::Audio)?;
        let id = track.id;
        let params = track.codec_params.as_ref()?.audio()?;
        let mut samples = Vec::new();
        let rate = match params.codec {
            CODEC_ID_OPUS => {
                let mut decoder = opus_decoder::OpusDecoder::new(48000, 1).ok()?;
                let mut frame = vec![0; decoder.max_frame_size_per_channel()];
                while let Some(packet) = reader.next_packet().ok()? {
                    if packet.track_id != id {
                        continue;
                    }
                    if packet.data.is_empty() || packet.data.len() > 65536 {
                        return None;
                    }
                    let n = decoder.decode(&packet.data, &mut frame, false).ok()?;
                    if n == 0 || samples.len() + n > 48000 * 301 {
                        return None;
                    }
                    samples.extend_from_slice(frame.get(..n)?);
                }
                48000
            }
            CODEC_ID_AAC => {
                let mut decoder = get_codecs()
                    .make_audio_decoder(params, &Default::default())
                    .ok()?;
                let mut frame = Vec::<i16>::new();
                let mut rate = None;
                while let Some(packet) = reader.next_packet().ok()? {
                    if packet.track_id != id {
                        continue;
                    }
                    let buf = decoder.decode(&packet).ok()?;
                    let hz = buf.spec().rate();
                    let channels = buf.spec().channels().count();
                    if !matches!(channels, 1 | 2)
                        || !(8000..=192000).contains(&hz)
                        || *rate.get_or_insert(hz) != hz
                        || samples.len() + buf.samples_interleaved() / channels > hz as usize * 301
                    {
                        return None;
                    }
                    frame.resize(buf.samples_interleaved(), 0);
                    buf.copy_to_slice_interleaved(&mut frame);
                    samples.extend(
                        frame
                            .chunks_exact(channels)
                            .map(|p| ((p[0] as i32 + p[channels - 1] as i32) / 2) as i16),
                    );
                }
                rate?
            }
            _ => return None,
        };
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
        .map_err(|_| ChatError::VoiceOutput)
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
            .ok_or(ChatError::VoiceOutput)?;
        let config = device
            .default_output_config()
            .map_err(|_| ChatError::VoiceOutput)?;
        if config.channels() == 0 || config.sample_rate().0 == 0 {
            return Err(ChatError::VoiceOutput);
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
            _ => Err(ChatError::VoiceOutput),
        }?;
        stream.play().map_err(|_| ChatError::VoiceOutput)?;
        let _timer = cx.spawn_in(w, async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(60))
                    .await;
                if !matches!(
                    this.update_in(cx, |v, _, cx| {
                        let Some(p) = &v.player else { return false };
                        if p.progress.failed.load(Relaxed) {
                            v.error = Some(ChatError::VoiceOutput);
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
            self.error = Some(ChatError::VoiceOutput);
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
                                            player.progress.seek_to(target.min(player.length - 1));
                                            cx.notify();
                                        }
                                    }),
                                )
                                .on_mouse_move(cx.listener(move |v, e: &MouseMoveEvent, _, cx| {
                                    if let Some(player) = &mut v.player {
                                        if player.scrubbing
                                            && e.pressed_button == Some(MouseButton::Left)
                                        {
                                            player.progress.seek_to(target.min(player.length - 1));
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

    #[cfg(feature = "desktop-tests")]
    #[test]
    #[ignore = "requires an audio output device"]
    fn voice_reaches_default_audio_output() {
        use gpui_kit::TestAppContext;
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let (view, cx) = app.add_window_view(super::Messenger::new);
        let progress = cx.update(|w, cx| {
            view.update(cx, |v, cx| {
                let mut clip =
                    Clip::decode(include_bytes!("../tests/fixtures/voice.m4a").to_vec()).unwrap();
                clip.samples.fill(0);
                v.play_voice("$test".into(), clip, w, cx).unwrap();
                v.player.as_ref().unwrap().progress.clone()
            })
        });
        for _ in 0..100 {
            if progress.displayed_position() > 0 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(!progress.failed.load(super::Relaxed));
        assert!(progress.displayed_position() > 0);
    }

    #[test]
    fn stereo_pcm_with_extra_wav_chunks_is_mixed_down() {
        let mut wav = std::io::Cursor::new(Vec::new());
        let spec = hound::WavSpec {
            channels: 2,
            sample_rate: 44100,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut writer = hound::WavWriter::new(&mut wav, spec).unwrap();
        for n in [4000i16, 2000, -500, -1500] {
            writer.write_sample(n).unwrap();
        }
        writer.finalize().unwrap();
        let mut bytes = wav.into_inner();
        bytes.splice(36..36, *b"JUNK\x02\0\0\0ab");
        let length = bytes.len() as u32 - 8;
        bytes[4..8].copy_from_slice(&length.to_le_bytes());
        let clip = Clip::decode(bytes).unwrap();
        assert_eq!(clip.samples, [3000, -1000]);
    }

    #[test]
    fn plays_aac_and_webm_voice_notes_in_memory() {
        for bytes in [
            include_bytes!("../tests/fixtures/voice.m4a").as_slice(),
            include_bytes!("../tests/fixtures/voice.webm").as_slice(),
        ] {
            let clip = Clip::decode(bytes.to_vec()).expect("voice format");
            assert!(clip.samples.len() >= clip.rate as usize / 12);
            assert!(clip.peaks.iter().any(|&v| v > 0.04));
            assert!(Clip::decode(bytes[..24].to_vec()).is_none());
        }
    }

    #[test]
    fn opus_trims_encoder_delay_and_padding_and_rejects_corruption() {
        // 100 ms of 440 Hz, encoded with ffmpeg's libopus at 24 kb/s.
        let bytes = include_bytes!("../tests/fixtures/tone.ogg");
        assert!(Clip::decode(bytes[..bytes.len() - 1].to_vec()).is_none());
        let mut bad = *bytes;
        bad[bytes.len() - 1] ^= 1;
        assert!(Clip::decode(bad.to_vec()).is_none());
        let clip = Clip::decode(bytes.to_vec()).unwrap();
        assert_eq!((clip.rate, clip.samples.len()), (48000, 4800));
        assert!(clip.peaks.iter().any(|&v| v > 0.05));
    }

    #[test]
    fn native_voice_round_trip_rejects_truncation_and_invalid_rate() {
        let samples = [0, 16384, -16384, 32767].repeat(400);
        let (mut wav, _, _) = crate::voice::encode(&samples, 16000).unwrap();
        let clip = Clip::decode(wav.clone()).unwrap();
        assert_eq!(clip.samples, samples);
        assert_eq!(clip.peaks.len(), 48);
        assert_eq!(clip.rate, 16000);
        assert!(Clip::decode(wav[..wav.len() - 1].to_vec()).is_none());
        wav[24..28].fill(0);
        assert!(Clip::decode(wav.clone()).is_none());
    }
}
