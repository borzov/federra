use super::*;
use element_native::Alerts;
use gpui_kit::base::Disableable;

impl Messenger {
    pub(super) fn room_notification_controls(
        &self,
        id: &str,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let current = self.rooms.iter().find(|r| r.id == id).map(|r| r.alerts);
        let controls = div().flex().flex_col().gap_3().children(
            [
                (
                    Alerts::Default,
                    tr("По умолчанию", "Default"),
                    tr("Как в общих настройках", "Use your general settings"),
                ),
                (
                    Alerts::All,
                    tr("Все сообщения", "All messages"),
                    tr("Уведомлять о каждом сообщении", "Notify for every message"),
                ),
                (
                    Alerts::Mentions,
                    tr("@упоминания и ключевые слова", "@mentions and keywords"),
                    tr(
                        "Только упоминания и заданные ключевые слова",
                        "Only mentions and your keywords",
                    ),
                ),
                (
                    Alerts::Silent,
                    tr("Выключить", "Mute"),
                    tr(
                        "Без уведомлений из этого чата",
                        "No notifications from this chat",
                    ),
                ),
            ]
            .into_iter()
            .enumerate()
            .map(|(i, (mode, label, hint))| {
                let id = id.to_owned();
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        component::radio::Radio::new(("room-alert", i))
                            .label(label)
                            .disabled(self.busy || current.is_none())
                            .checked(current == Some(mode))
                            .on_change(cx.listener(move |v, _, w, cx| {
                                let Some(s) = v.session.clone() else { return };
                                let room = id.clone();
                                v.run(
                                    w,
                                    cx,
                                    move || {
                                        s.set_alerts(room.clone(), mode)?;
                                        Ok(room)
                                    },
                                    move |v, room, _, _| {
                                        if let Some(chat) =
                                            v.rooms.iter_mut().find(|c| c.id == room)
                                        {
                                            chat.alerts = mode;
                                        }
                                    },
                                );
                            })),
                    )
                    .child(
                        div()
                            .pl_6()
                            .text_color(tone(0x536980))
                            .text_sm()
                            .child(hint),
                    )
            }),
        );
        #[cfg(target_os = "macos")]
        let controls = controls.child(self.sound_controls(id, cx));
        controls
    }

    #[cfg(not(target_os = "macos"))]
    pub(super) fn load_room_sound(&mut self, _: &str, _: &mut Context<Self>) {}
}

#[cfg(target_os = "macos")]
pub(super) use mac::{Sound, clear_sounds, named};

#[cfg(target_os = "macos")]
mod mac {
    use super::*;
    use std::{
        fs,
        io::{self, Read, Write},
        path::PathBuf,
    };
    use uuid::Uuid;

    #[derive(Default)]
    pub(crate) struct Sound {
        saved: Option<String>,
        pending: Option<(String, Arc<Vec<u8>>)>,
    }

    fn folder() -> io::Result<PathBuf> {
        Ok(dirs::home_dir()
            .ok_or(io::ErrorKind::NotFound)?
            .join("Library/Sounds"))
    }

    fn filename(id: Uuid) -> String {
        format!("Federra-{id}.wav")
    }

    pub(crate) fn clear_sounds() -> io::Result<()> {
        clear_in(folder()?)
    }

    fn clear_in(dir: PathBuf) -> io::Result<()> {
        let entries = match fs::read_dir(dir) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
            other => other?,
        };
        for entry in entries {
            let entry = entry?;
            let os_name = entry.file_name();
            if let Some(name) = os_name.to_str()
                && let Some(id) = name
                    .strip_prefix("Federra-")
                    .and_then(|s| s.strip_suffix(".wav"))
                && let Ok(id) = Uuid::parse_str(id)
                && name == filename(id)
                && entry.file_type()?.is_file()
            {
                fs::remove_file(entry.path())?;
            }
        }
        Ok(())
    }

    pub(crate) fn named(s: &Session, room: &str) -> Option<String> {
        let (id, _) = s.room_sound(room).ok()??;
        let name = filename(id);
        folder().ok()?.join(&name).is_file().then_some(name)
    }

    fn read_wav(path: PathBuf) -> Result<(String, Arc<Vec<u8>>), ChatError> {
        const MAX: u64 = 6 * 1024 * 1024;
        let name = path
            .file_name()
            .ok_or(ChatError::Attachment)?
            .to_string_lossy()
            .into_owned();
        if !path.is_file() {
            return Err(ChatError::Attachment);
        }
        let mut bytes = Vec::new();
        fs::File::open(path)
            .and_then(|file| file.take(MAX + 1).read_to_end(&mut bytes))
            .map_err(|_| ChatError::Attachment)?;
        if bytes.len() as u64 > MAX {
            return Err(ChatError::Attachment);
        }
        let wav = hound::WavReader::new(bytes.as_slice()).map_err(|_| ChatError::Attachment)?;
        let spec = wav.spec();
        if !(1..=2).contains(&spec.channels)
            || !(8000..=48000).contains(&spec.sample_rate)
            || spec.bits_per_sample != 16
            || spec.sample_format != hound::SampleFormat::Int
            || wav.duration() == 0
            || wav.duration() >= 30 * spec.sample_rate
            || wav.len() as usize * 2 > bytes.len()
            || wav.into_samples::<i16>().any(|s| s.is_err())
        {
            return Err(ChatError::Attachment);
        }
        Ok((name, Arc::new(bytes)))
    }

    fn save(
        s: &Session,
        room: &str,
        pending: Option<(String, Arc<Vec<u8>>)>,
    ) -> Result<Option<String>, ChatError> {
        let old = s.room_sound(room)?;
        let dir = folder().map_err(|_| ChatError::Storage)?;
        let saved = if let Some((name, bytes)) = pending {
            fs::create_dir_all(&dir).map_err(|_| ChatError::Storage)?;
            let id = Uuid::new_v4();
            let mut file = tempfile::NamedTempFile::new_in(&dir).map_err(|_| ChatError::Storage)?;
            file.write_all(&bytes).map_err(|_| ChatError::Storage)?;
            file.into_temp_path()
                .persist_noclobber(dir.join(filename(id)))
                .map_err(|_| ChatError::Storage)?;
            if let Err(e) = s.set_room_sound(room, Some((id, name.clone()))) {
                let _ = fs::remove_file(dir.join(filename(id)));
                return Err(e);
            }
            Some(name)
        } else {
            s.set_room_sound(room, None)?;
            None
        };
        if let Some((id, _)) = old {
            let _ = fs::remove_file(dir.join(filename(id)));
        }
        Ok(saved)
    }

    impl Messenger {
        pub(crate) fn load_room_sound(&mut self, id: &str, cx: &mut Context<Self>) {
            let Some(s) = self.session.clone() else {
                return;
            };
            let room = id.to_owned();
            let task = cx.background_spawn(async move { s.room_sound(&room) });
            cx.spawn(async move |this, cx| {
                let result = task.await;
                let _ = this.update(cx, |v, cx| {
                    match result {
                        Ok(value) => v.desktop.sound.saved = value.map(|(_, name)| name),
                        Err(e) => v.error = Some(e),
                    }
                    cx.notify();
                });
            })
            .detach();
        }

        fn pick_sound(&mut self, w: &mut Window, cx: &mut Context<Self>) {
            let picker = cx.prompt_for_paths(PathPromptOptions {
                files: true,
                directories: false,
                multiple: false,
                prompt: Some(tr("Выбрать WAV", "Choose WAV").into()),
            });
            cx.spawn_in(w, async move |this, cx| {
                let choice = picker.await;
                let _ = this.update_in(cx, |v, w, cx| {
                    let path = match choice {
                        Ok(Ok(Some(mut paths))) => paths.pop(),
                        Ok(Ok(None)) => return,
                        _ => None,
                    };
                    v.desktop.sound.pending = None;
                    v.run(
                        w,
                        cx,
                        move || read_wav(path.ok_or(ChatError::Attachment)?),
                        |v, file, _, _| v.desktop.sound.pending = Some(file),
                    );
                });
            })
            .detach();
        }

        pub(crate) fn sound_controls(
            &self,
            id: &str,
            cx: &mut Context<Self>,
        ) -> impl IntoElement + use<> {
            let sound = &self.desktop.sound;
            let action = |reset: bool| {
                let id = id.to_owned();
                Button::new(if reset { "reset-sound" } else { "save-sound" })
                    .label(if reset {
                        tr("Сброс", "Reset")
                    } else {
                        tr("Сохранить", "Save")
                    })
                    .disabled(
                        self.busy
                            || if reset {
                                sound.saved.is_none()
                            } else {
                                sound.pending.is_none()
                            },
                    )
                    .on_click(cx.listener(move |v, _, w, cx| {
                        let Some(s) = v.session.clone() else { return };
                        let pending = if reset {
                            None
                        } else {
                            let Some(file) = v.desktop.sound.pending.clone() else {
                                return;
                            };
                            Some(file)
                        };
                        let room = id.clone();
                        v.run(
                            w,
                            cx,
                            move || save(&s, &room, pending),
                            |v, name, _, _| {
                                v.desktop.sound.saved = name;
                                v.desktop.sound.pending = None;
                            },
                        );
                    }))
            };
            div()
                .flex()
                .flex_col()
                .gap_2()
                .mt_3()
                .child(div().text_lg().child(tr("Звук", "Sound")))
                .child(
                    sound
                        .saved
                        .clone()
                        .unwrap_or_else(|| tr("По умолчанию", "Default").to_owned()),
                )
                .child(div().text_sm().child(tr(
                    "На этом Mac · WAV PCM 16 бит, 8–48 кГц, до 6 МБ, менее 30 с",
                    "On this Mac · 16-bit PCM WAV, 8–48 kHz, up to 6 MB, under 30 s",
                )))
                .children(sound.pending.as_ref().map(|(name, _)| name.clone()))
                .child(
                    div()
                        .flex()
                        .gap_2()
                        .child(
                            Button::new("pick-sound")
                                .label(tr("Обзор…", "Browse…"))
                                .disabled(self.busy)
                                .on_click(cx.listener(|v, _, w, cx| v.pick_sound(w, cx))),
                        )
                        .child(action(false))
                        .child(action(true)),
                )
        }
    }

    #[cfg(test)]
    mod tests {
        use super::{Uuid, clear_in, filename, fs, read_wav};
        #[test]
        fn only_short_complete_wav_files_are_accepted() {
            let d = tempfile::tempdir().unwrap();
            let path = d.path().join("chime.wav");
            fs::write(&path, b"text").unwrap();
            assert!(read_wav(path.clone()).is_err());
            for len in [0, 8000, 240000] {
                let mut wav = hound::WavWriter::create(
                    &path,
                    hound::WavSpec {
                        channels: 1,
                        sample_rate: 8000,
                        bits_per_sample: 16,
                        sample_format: hound::SampleFormat::Int,
                    },
                )
                .unwrap();
                for _ in 0..len {
                    wav.write_sample(1i16).unwrap();
                }
                wav.finalize().unwrap();
                assert_eq!(read_wav(path.clone()).is_ok(), len == 8000);
            }
        }

        #[test]
        fn wipe_preserves_other_sounds() {
            let d = tempfile::tempdir().unwrap();
            let own = d.path().join(filename(Uuid::new_v4()));
            let other = d.path().join("Federra-bell.wav");
            fs::write(&own, []).unwrap();
            fs::write(&other, []).unwrap();
            clear_in(d.path().to_owned()).unwrap();
            assert!(!own.exists());
            assert!(other.exists());
        }
    }
}
