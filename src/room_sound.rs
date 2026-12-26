use super::*;
use component::menu::{DropdownMenu, PopupMenuItem};
use element_native::Alerts;
use gpui_kit::base::Disableable;

#[derive(Clone, Debug, PartialEq, Action)]
#[action(namespace = messenger, no_json)]
pub(super) enum RoomSoundMenuAction {
    Alert(String, Alerts),
    ResetSound(String, bool),
    CustomSound,
}

impl Messenger {
    pub(super) fn room_sound_menu_action(
        &mut self,
        action: &RoomSoundMenuAction,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy {
            return;
        }
        match action {
            RoomSoundMenuAction::Alert(room_id, mode) => {
                let current = self.rooms.iter().find(|r| r.id == *room_id).map(|r| r.alerts);
                if current == Some(*mode) {
                    return;
                }
                let Some(s) = self.session.clone() else { return };
                let room = room_id.clone();
                let mode = *mode;
                self.run(
                    w,
                    cx,
                    move || {
                        s.set_alerts(room.clone(), mode)?;
                        Ok(room)
                    },
                    move |v, room, _, cx| {
                        if let Some(chat) = v.rooms.iter_mut().find(|c| c.id == room) {
                            chat.alerts = mode;
                        }
                        cx.emit(settings::Change::RefreshRooms);
                    },
                );
            }
            RoomSoundMenuAction::ResetSound(room, saved) => {
                #[cfg(target_os = "macos")]
                self.reset_sound_choice(room.clone(), *saved, w, cx);
                #[cfg(not(target_os = "macos"))]
                let _ = (room, saved);
            }
            RoomSoundMenuAction::CustomSound => {
                #[cfg(target_os = "macos")]
                self.choose_custom_sound(cx);
            }
        }
    }

    pub(super) fn room_notification_controls(
        &self,
        id: &str,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let current = self.rooms.iter().find(|r| r.id == id).map(|r| r.alerts);
        let modes = [
            (Alerts::Default, tr::app_default()),
            (Alerts::All, tr::all_messages()),
            (Alerts::Mentions, tr::mentions_and_keywords_label()),
            (Alerts::Silent, tr::no_alerts()),
        ];
        let title = tr::receive();
        let caption = modes
            .iter()
            .find(|(mode, _)| Some(*mode) == current)
            .map_or("—", |(_, label)| *label);
        let owner = cx.weak_entity();
        let room_id = id.to_owned();
        let trigger = Button::new("room-alert-mode")
            .compact()
            .disabled(self.busy || current.is_none())
            .label(format!("{caption}  ▾"))
            .accessibility_label(format!("{title} · {caption}"));
        let control: AnyElement = if cfg!(all(target_os = "macos", not(test))) {
            let room_for_menu = room_id.clone();
            trigger
                .on_click(move |event, w, cx| {
                    let menu = modes.into_iter().fold(
                        component::native_menu::NativeMenu::new(),
                        |menu, (mode, label)| {
                            menu.menu_with_check(
                                label,
                                current == Some(mode),
                                Box::new(RoomSoundMenuAction::Alert(room_for_menu.clone(), mode)),
                            )
                        },
                    );
                    menu.show(event.position(), w, cx);
                })
                .into_any_element()
        } else {
            trigger
                .dropdown_menu(move |mut menu, _, _| {
                    for (i, (mode, label)) in modes.into_iter().enumerate() {
                        let owner = owner.clone();
                        let id = room_id.clone();
                        menu = menu.item(
                            PopupMenuItem::element(move |_, _| {
                                appearance::menu_label()
                                    .id(("room-alert", i))
                                    .test_support()
                                    .child(label)
                            })
                            .accessibility_label(label)
                            .checked(current == Some(mode))
                            .on_click(move |_, w, cx| {
                                let _ = owner.update(cx, |v, cx| {
                                    if v.busy || current == Some(mode) {
                                        return;
                                    }
                                    let Some(s) = v.session.clone() else { return };
                                    let room = id.clone();
                                    v.run(
                                        w,
                                        cx,
                                        move || {
                                            s.set_alerts(room.clone(), mode)?;
                                            Ok(room)
                                        },
                                        move |v, room, _, cx| {
                                            if let Some(chat) =
                                                v.rooms.iter_mut().find(|c| c.id == room)
                                            {
                                                chat.alerts = mode;
                                            }
                                            cx.emit(settings::Change::RefreshRooms);
                                        },
                                    );
                                });
                            }),
                        );
                    }
                    menu
                })
                .into_any_element()
        };
        let controls = drawer::form_group().child(
            drawer::form_row().child(title).child(control),
        );
        #[cfg(target_os = "macos")]
        let controls = controls
            .child(drawer::separator())
            .child(self.sound_controls(id, cx));
        div()
            .flex()
            .flex_col()
            .child(drawer::heading(tr::for_me_in_this_room()))
            .child(controls)
            .child(
                drawer::form_row()
                    .mt_3()
                    .child(tr::general_notification_settings())
                    .child(
                        Button::new("general-notifications")
                            .compact()
                            .label(tr::open())
                            .on_click(cx.listener(|_, _, _, cx| {
                                cx.emit(settings::Change::OpenNotifications)
                            })),
                    ),
            )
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
        custom: bool,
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
                prompt: Some(tr::choose_wav().into()),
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
            let owner = cx.weak_entity();
            let title = tr::sound_on_this_mac();
            let default = tr::default();
            let caption = sound.saved.clone().unwrap_or_else(|| default.to_owned());
            let room = id.to_owned();
            let saved = sound.saved.is_some();
            div()
                .flex()
                .flex_col()
                .child(
                    drawer::form_row().child(title).child({
                        let trigger = Button::new("room-sound")
                            .compact()
                            .disabled(self.busy)
                            .accessibility_label(format!("{title} · {caption}"))
                            .tooltip(caption.clone())
                            .child(
                                div()
                                    .flex()
                                    .gap_1()
                                    .max_w(px(190.))
                                    .child(div().min_w_0().truncate().child(caption))
                                    .child("▾"),
                            );
                        if cfg!(all(target_os = "macos", not(test))) {
                            let room_for_menu = room.clone();
                            trigger
                                .on_click(move |event, w, cx| {
                                    component::native_menu::NativeMenu::new()
                                        .menu_with_check(
                                            default,
                                            !saved,
                                            Box::new(RoomSoundMenuAction::ResetSound(
                                                room_for_menu.clone(),
                                                saved,
                                            )),
                                        )
                                        .separator()
                                        .menu_with_check(
                                            tr::custom_sound(),
                                            saved,
                                            Box::new(RoomSoundMenuAction::CustomSound),
                                        )
                                        .show(event.position(), w, cx);
                                })
                                .into_any_element()
                        } else {
                            trigger
                                .dropdown_menu(move |menu, _, _| {
                                    let reset = owner.clone();
                                    let room = room.clone();
                                    let custom = owner.clone();
                                    menu.item(
                                        PopupMenuItem::element(move |_, _| {
                                            appearance::menu_label()
                                                .id("reset-sound")
                                                .test_support()
                                                .child(default)
                                        })
                                        .accessibility_label(default)
                                        .checked(!saved)
                                        .on_click(
                                            move |_, w, cx| {
                                                let _ = reset.update(cx, |v, cx| {
                                                    if v.busy {
                                                        return;
                                                    }
                                                    if saved {
                                                        v.set_sound(room.clone(), None, w, cx);
                                                    } else {
                                                        v.desktop.sound.custom = false;
                                                        v.desktop.sound.pending = None;
                                                        cx.notify();
                                                    }
                                                });
                                            },
                                        ),
                                    )
                                    .separator()
                                    .item(
                                        appearance::menu_choice(tr::custom_sound()).on_click(
                                            move |_, _, cx| {
                                                let _ = custom.update(cx, |v, cx| {
                                                    v.desktop.sound.custom = true;
                                                    cx.notify();
                                                });
                                            },
                                        ),
                                    )
                                })
                                .into_any_element()
                        }
                    }),
                )
                .when(sound.custom, |d| {
                    let id = id.to_owned();
                    d.child(drawer::separator()).child(
                        drawer::form_row()
                            .flex_wrap()
                            .child(
                                drawer::form_label(
                                    sound.pending.as_ref().map_or_else(
                                        || tr::wav_prompt().to_owned(),
                                        |(name, _)| name.clone(),
                                    ),
                                    tr::duration_16_bit_pcm_wav_8_48_khz(),
                                )
                                .min_w_0()
                                .flex_1(),
                            )
                            .child(
                                Button::new("pick-sound")
                                    .compact()
                                    .label(tr::browse())
                                    .disabled(self.busy)
                                    .on_click(cx.listener(|v, _, w, cx| v.pick_sound(w, cx))),
                            )
                            .child(
                                Button::new("save-sound")
                                    .compact()
                                    .label(tr::save())
                                    .disabled(self.busy || sound.pending.is_none())
                                    .on_click(cx.listener(move |v, _, w, cx| {
                                        if let Some(file) = v.desktop.sound.pending.clone() {
                                            v.set_sound(id.clone(), Some(file), w, cx);
                                        }
                                    })),
                            )
                            .child(
                                Button::new("cancel-sound")
                                    .compact()
                                    .label(tr::cancel())
                                    .disabled(self.busy)
                                    .on_click(cx.listener(|v, _, _, cx| {
                                        v.desktop.sound.pending = None;
                                        v.desktop.sound.custom = false;
                                        cx.notify();
                                    })),
                            ),
                    )
                })
        }

        pub(super) fn reset_sound_choice(
            &mut self,
            room: String,
            saved: bool,
            w: &mut Window,
            cx: &mut Context<Self>,
        ) {
            if saved {
                self.set_sound(room, None, w, cx);
            } else {
                self.desktop.sound.custom = false;
                self.desktop.sound.pending = None;
                cx.notify();
            }
        }

        pub(super) fn choose_custom_sound(&mut self, cx: &mut Context<Self>) {
            self.desktop.sound.custom = true;
            cx.notify();
        }

        fn set_sound(
            &mut self,
            room: String,
            pending: Option<(String, Arc<Vec<u8>>)>,
            w: &mut Window,
            cx: &mut Context<Self>,
        ) {
            let Some(s) = self.session.clone() else {
                return;
            };
            self.run(
                w,
                cx,
                move || save(&s, &room, pending),
                |v, name, _, _| {
                    v.desktop.sound = Sound {
                        saved: name,
                        ..Default::default()
                    };
                },
            );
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
