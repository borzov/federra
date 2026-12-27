mod upload;
mod viewer;
use super::*;
use element_native::{MediaKind, Transfer};
use voice::Recording;

pub(super) fn label(post: &Post) -> String {
    let title = match post.media {
        Some(MediaKind::Photo) => crate::tr::photo(),
        Some(MediaKind::Video) => crate::tr::video(),
        Some(MediaKind::Voice) => crate::tr::voice_message_short(),
        Some(MediaKind::Audio) => crate::tr::audio(),
        Some(MediaKind::Sticker) => crate::tr::sticker(),
        _ => crate::tr::file(),
    };
    let duration = post
        .duration_ms
        .map(|ms| format!(" · {}:{:02}", ms / 60000, ms / 1000 % 60))
        .unwrap_or_default();
    format!(
        "{title}{duration} · {}",
        post.filename.as_deref().unwrap_or_default()
    )
}

pub(super) struct Panel {
    pub(super) point: Entity<InputState>,
    items: Vec<Post>,
    pub(super) recording: Option<Recording>,
    timer: Option<Task<()>>,
    pub(super) image: Option<(String, Arc<Image>)>,
    zoomed: bool,
    entered_fullscreen: bool,
    pub(super) upload: Option<upload::Preview>,
    #[cfg(target_os = "macos")]
    video: Option<std::process::ChildStdin>,
    playing: Option<tempfile::NamedTempFile>,
    status: &'static str,
}

fn player_suffix(kind: MediaKind, data: &[u8]) -> Result<&'static str, ChatError> {
    // Never let an untrusted filename choose the desktop handler.
    if data.get(4..8) == Some(b"ftyp") {
        return Ok(if kind == MediaKind::Video {
            ".mp4"
        } else {
            ".m4a"
        });
    }
    if kind == MediaKind::Video && !data.starts_with(&[0x1a, 0x45, 0xdf, 0xa3]) {
        return Err(ChatError::Attachment);
    }
    if data.starts_with(b"RIFF") && data.get(8..12) == Some(b"WAVE") {
        return Ok(".wav");
    }
    if data.starts_with(b"OggS") {
        return Ok(".ogg");
    }
    if data.starts_with(b"ID3") || data.starts_with(&[0xff, 0xfb]) {
        return Ok(".mp3");
    }
    if data.starts_with(&[0x1a, 0x45, 0xdf, 0xa3]) {
        return Ok(".webm");
    }
    Err(ChatError::Attachment)
}

impl Messenger {
    fn media_panel(w: &mut Window, cx: &mut Context<Self>) -> Panel {
        Panel {
            point: cx.new(|cx| {
                InputState::new(w, cx).placeholder(crate::tr::latitude_longitude_55_75_37_61())
            }),
            items: vec![],
            recording: None,
            timer: None,
            image: None,
            zoomed: false,
            entered_fullscreen: false,
            upload: None,
            #[cfg(target_os = "macos")]
            video: None,
            playing: None,
            status: "",
        }
    }

    pub(super) fn attachment_menu(&self) -> AnyElement {
        use toolbar::{Command::*, Item};
        toolbar::commands(
            view::toolbar_button(
                "pick-file",
                include_bytes!("icons/paperclip.svg"),
                tr::attachments_title(),
            ),
            self.current
                .as_ref()
                .map(|r| r.id.clone())
                .unwrap_or_default(),
            Anchor::BottomLeft,
            vec![
                Item::Action(
                    tr::photo_video_or_file(),
                    include_bytes!("icons/file-text.svg"),
                    File,
                ),
                Item::Action(
                    tr::sticker_from_file(),
                    include_bytes!("icons/smile.svg"),
                    Sticker,
                ),
                Item::Separator,
                Item::Action(tr::poll(), include_bytes!("icons/chart-column.svg"), Poll),
                Item::Action(
                    tr::location(),
                    include_bytes!("icons/map-pin.svg"),
                    Location,
                ),
                Item::Action(
                    tr::record_voice_message(),
                    include_bytes!("icons/mic.svg"),
                    Voice,
                ),
            ],
        )
    }

    pub(super) fn show_media(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy || self.inline_recording() {
            return;
        }
        self.media = Some(Self::media_panel(w, cx));
        self.gallery_page(None, w, cx);
    }

    fn gallery_page(&mut self, before: Option<String>, w: &mut Window, cx: &mut Context<Self>) {
        let Some(timeline) = self.timeline.clone() else {
            return;
        };
        let older = before.is_some();
        self.run(
            w,
            cx,
            move || timeline.gallery(before),
            move |v, items, _, _| {
                if let Some(panel) = &mut v.media {
                    if items.is_empty() && older {
                        panel.status = crate::tr::start_of_history();
                        return;
                    }

                    panel.items = items;
                    panel.status = if panel.items.is_empty() {
                        crate::tr::no_attachments_in_local_history()
                    } else {
                        ""
                    };
                }
            },
        );
    }

    pub(super) fn record(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.current_call().is_some()
            || self.busy
            || self.connection == Some(Connection::Expired)
            || self.session.is_none()
            || self.current.is_none()
        {
            return;
        }
        self.player = None;
        match Recording::start() {
            Err(err) => self.error = Some(err),
            Ok(mic) => {
                self.error = None;
                self.clear_selection_state();
                self.thread = None;
                self.poll_draft = None;
                self.editing = None;
                self.focus.focus(w, cx);
                let panel = self.media.get_or_insert_with(|| Self::media_panel(w, cx));
                panel.recording = Some(mic);
                panel.timer = Some(cx.spawn_in(w, async move |this, cx| {
                    loop {
                        cx.background_executor()
                            .timer(std::time::Duration::from_secs(1))
                            .await;
                        let active = this.update_in(cx, |v, _, cx| {
                            let Some(mic) = v.media.as_mut().and_then(|p| p.recording.as_mut())
                            else {
                                return false;
                            };
                            cx.notify();
                            if mic.started.elapsed().as_secs() >= mic.seconds() {
                                mic.stop();
                                return false;
                            }
                            true
                        });
                        if !matches!(active, Ok(true)) {
                            break;
                        }
                    }
                }));
            }
        }
        cx.notify();
    }

    fn review_voice(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let Some(p) = &mut self.media else { return };
        p.timer = None;
        let Some(mic) = &mut p.recording else { return };
        let result = mic
            .snapshot()
            .and_then(|(samples, rate)| {
                playback::Clip::from_samples(samples, rate).ok_or(ChatError::Microphone)
            })
            .and_then(|clip| self.play_voice(String::new(), clip, w, cx));
        self.error = result.err();
        cx.notify();
    }

    fn send_voice(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let (Some(s), Some(room), Some(p)) =
            (self.session.clone(), self.current.clone(), &mut self.media)
        else {
            return;
        };
        p.timer = None;
        self.player = None;
        let Some(mic) = &mut p.recording else {
            return;
        };
        match mic.snapshot() {
            Err(err) => {
                self.error = Some(err);
                cx.notify()
            }
            Ok((samples, rate)) => self.run_from_recorder(
                w,
                cx,
                move || {
                    let (data, ms, peaks) = voice::encode(&samples, rate)?;
                    s.enqueue_voice(room.id, data, ms, peaks)
                },
                |v, _, w, cx| {
                    v.media = None;
                    v.refresh(w, cx)
                },
            ),
        }
    }

    pub(super) fn preview_button(
        &self,
        post: &Post,
        kind: MediaKind,
        index: usize,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let event = post.id.clone();
        let image = matches!(kind, MediaKind::Photo | MediaKind::Sticker);
        let (icon, label) = if kind == MediaKind::Voice {
            self.voice_action(&event)
        } else if image {
            (include_bytes!("icons/eye.svg").as_slice(), tr::open())
        } else {
            (
                include_bytes!("icons/play.svg").as_slice(),
                tr::open_in_player(),
            )
        };
        actions::menu_item(("preview", index), icon, label)
            .on_click(cx.listener(move |v, _, w, cx| v.open_media(event.clone(), kind, w, cx)))
    }

    pub(super) fn open_media(
        &mut self,
        event: String,
        kind: MediaKind,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let image = matches!(kind, MediaKind::Photo | MediaKind::Sticker);
        if self.busy {
            return;
        }
        let (Some(s), Some(room)) = (self.session.clone(), self.current.clone()) else {
            return;
        };
        self.action_menu = None;
        if kind == MediaKind::Voice && self.player.as_ref().is_some_and(|p| p.event == event) {
            return self.toggle_playback(cx);
        }
        let room_id = room.id.clone();
        let request = Transfer::new();
        self.transfer = Some(request.clone());
        let key = event.clone();
        self.player = None;

        self.run(
            w,
            cx,
            move || {
                use std::io::Write;
                let data = request.download(s.clone(), room.id, event, false)?;
                if image {
                    let data = element_native::display_photo(&data)?;
                    return Ok((
                        Some(Arc::new(Image::from_bytes(ImageFormat::Png, data))),
                        None,
                        None,
                    ));
                }
                if kind == MediaKind::Voice {
                    if let Some(clip) = playback::Clip::decode(&data) {
                        return Ok((None, None, Some(clip)));
                    }
                    // Never pass a rejected Opus voice clip to an external application.
                    if data.starts_with(b"OggS") && data.get(28..36) == Some(b"OpusHead") {
                        return Err(ChatError::Attachment);
                    }
                }
                let suffix = player_suffix(kind, &data)?;
                let mut file = s.playback_file(suffix)?;
                file.write_all(&data).map_err(|_| ChatError::Attachment)?;
                Ok((None, Some(file), None))
            },
            move |v, (image, file, clip), w, cx| {
                if v.privacy.locked
                    || v.connection == Some(Connection::Expired)
                    || v.current.as_ref().is_none_or(|c| c.id != room_id)
                {
                    return;
                }
                if let Some(clip) = clip {
                    if let Err(e) = v.play_voice(key, clip, w, cx) {
                        v.error = Some(e);
                    }
                    return;
                }
                let p = v.media.get_or_insert_with(|| Self::media_panel(w, cx));
                p.zoomed = false;
                p.image = image.map(|image| (key, image));
                v.focus.focus(w, cx);
                #[cfg(target_os = "macos")]
                {
                    p.video = None;
                    if let Some(movie) = file
                        .as_ref()
                        .filter(|f| f.path().extension().is_some_and(|ext| ext == "mp4"))
                        && let Ok(exe) = std::env::current_exe()
                        && exe.ends_with("Contents/MacOS/federra")
                    {
                        let player = std::process::Command::new(exe.with_file_name("FederraVideo"))
                            .arg(movie.path())
                            .stdin(std::process::Stdio::piped())
                            .spawn();
                        match player {
                            Ok(mut child) => {
                                p.video = child.stdin.take();
                                p.playing = None;
                                p.status = tr::video_opened_in_a_federra_window();
                                std::thread::spawn(move || {
                                    let _ = child.wait();
                                    drop(file);
                                });
                            }
                            Err(_) => v.error = Some(ChatError::Attachment),
                        }
                        return;
                    }
                }
                if let Some(file) = file {
                    let ext = file
                        .path()
                        .extension()
                        .and_then(|e| e.to_str())
                        .unwrap_or("file");
                    let detail = crate::tr::external_viewer_warning(&ext);
                    let answer = w.prompt(
                        PromptLevel::Warning,
                        tr::open_in_external_application(),
                        Some(&detail),
                        &[tr::cancel(), tr::open()],
                        cx,
                    );
                    cx.spawn_in(w, async move |this, cx| {
                        if matches!(answer.await, Ok(1)) {
                            let _ = this.update_in(cx, |v, _, cx| {
                                let Some(p) = &mut v.media else { return };
                                p.playing = Some(file);
                                if let Some(playing) = &p.playing {
                                    if open::that_detached(playing.path()).is_err() {
                                        v.error = Some(ChatError::Attachment);
                                    } else {
                                        p.status =
                                            crate::tr::the_temporary_file_will_be_deleted_when();
                                    }
                                }
                                cx.notify();
                            });
                        }
                    })
                    .detach();
                }
            },
        );
    }

    pub(super) fn inline_recording(&self) -> bool {
        self.media
            .as_ref()
            .is_some_and(|p| p.recording.is_some() && p.image.is_none() && p.upload.is_none())
    }

    pub(super) fn inline_voice_recorder(&self, cx: &Context<Self>) -> Stateful<Div> {
        let Some(mic) = self.media.as_ref().and_then(|p| p.recording.as_ref()) else {
            return div().id("inline-voice-recorder");
        };
        let limit = mic.seconds();
        let elapsed = mic.elapsed_seconds();
        let active = mic.active();
        div()
            .id("inline-voice-recorder")
            .opacity(self.motion.recording)
            .bg(tone(0xffffff))
            .border_t_1()
            .border_color(tone(0xe6ecf2))
            .px_4()
            .py(px(10.))
            .flex()
            .items_center()
            .gap_3()
            .child(
                div()
                    .flex_none()
                    .size(px(10.))
                    .rounded_full()
                    .bg(if active {
                        rgb(0xd93044)
                    } else {
                        tone(0x8496ab)
                    }),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_sm()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(tone(0x18191c))
                    .child(format!(
                        "{} · {}:{:02} / {}:{:02}",
                        if !active {
                            crate::tr::recording_complete()
                        } else {
                            crate::tr::recording()
                        },
                        elapsed / 60,
                        elapsed % 60,
                        limit / 60,
                        limit % 60
                    )),
            )
            .when(self.player.is_none(), |d| {
                d.child(
                    Button::new("review-voice")
                        .compact()
                        .label(if active {
                            tr::stop_and_listen()
                        } else {
                            tr::listen()
                        })
                        .on_click(cx.listener(|v, _, w, cx| v.review_voice(w, cx))),
                )
            })
            .child(
                Button::new("cancel-voice")
                    .compact()
                    .label(crate::tr::cancel_recording())
                    .on_click(cx.listener(|v, _, w, cx| {
                        if !v.busy {
                            v.leave_viewer(w, cx);
                        }
                    })),
            )
            .child(
                Button::new("send-voice")
                    .compact()
                    .primary()
                    .label(crate::tr::send_voice_message())
                    .on_click(cx.listener(|v, _, w, cx| v.send_voice(w, cx))),
            )
    }

    pub(super) fn media_view(
        &self,
        p: &Panel,
        fullscreen: bool,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        if let Some(preview) = &p.upload {
            return self.upload_view(preview, cx);
        }
        if let Some((id, image)) = &p.image {
            return self.photo_view(p, id, image.clone(), fullscreen, cx);
        }
        let room = self
            .current
            .as_ref()
            .map(|c| c.title.clone())
            .unwrap_or_default();
        let root = div()
            .bg(tone(0xf1f5fa))
            .flex()
            .flex_col()
            .p_4()
            .gap_3()
            .flex_1()
            .min_h_0()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(
                        view::tool(
                            "close-media",
                            include_bytes!("icons/arrow-left.svg"),
                            tr::back(),
                        )
                        .on_click(cx.listener(|v, _, w, cx| {
                            if !v.busy {
                                v.leave_viewer(w, cx)
                            }
                        })),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_lg()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(crate::tr::attachments_room(&room)),
                    ),
            );
        let root = root.children(self.voice_bar(cx));
        if self.inline_recording() {
            return root.child(self.inline_voice_recorder(cx));
        }
        root.child(
            div()
                .flex()
                .flex_wrap()
                .gap_2()
                .child(
                    Button::new("file")
                        .primary()
                        .icon(
                            component::Icon::default().data(include_bytes!("icons/paperclip.svg")),
                        )
                        .label(crate::tr::photo_video_or_file())
                        .on_click(cx.listener(|v, _, w, cx| v.pick_file(false, w, cx))),
                )
                .child(
                    Button::new("sticker")
                        .icon(component::Icon::default().data(include_bytes!("icons/smile.svg")))
                        .label(crate::tr::sticker_from_file())
                        .on_click(cx.listener(|v, _, w, cx| v.pick_file(true, w, cx))),
                )
                .child(
                    Button::new("record")
                        .icon(component::Icon::default().data(include_bytes!("icons/mic.svg")))
                        .label(crate::tr::record_voice_message())
                        .on_click(cx.listener(|v, _, w, cx| v.record(w, cx))),
                ),
        )
        .child(
            div()
                .flex()
                .gap_2()
                .child(
                    Input::new(&p.point)
                        .aria_label(crate::tr::latitude_longitude())
                        .flex_1(),
                )
                .child(
                    Button::new("location")
                        .icon(component::Icon::default().data(include_bytes!("icons/map-pin.svg")))
                        .label(crate::tr::send_location())
                        .on_click(cx.listener(|v, _, w, cx| {
                            let (Some(s), Some(room), Some(p)) =
                                (v.session.clone(), v.current.clone(), &v.media)
                            else {
                                return;
                            };
                            let point = p.point.read(cx).value().to_string();
                            v.run(
                                w,
                                cx,
                                move || s.enqueue_location(room.id, point),
                                |v, _, w, cx| {
                                    v.media = None;
                                    v.refresh(w, cx)
                                },
                            );
                        })),
                ),
        )
        .child(
            div()
                .flex()
                .gap_2()
                .items_center()
                .flex_wrap()
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(crate::tr::media_and_files()),
                )
                .child(
                    Button::new("latest-media")
                        .ghost()
                        .compact()
                        .label(crate::tr::latest())
                        .on_click(cx.listener(|v, _, w, cx| v.gallery_page(None, w, cx))),
                )
                .when(p.items.len() == 50, |d| {
                    d.child(
                        Button::new("older-media")
                            .ghost()
                            .compact()
                            .label(crate::tr::earlier())
                            .on_click(cx.listener(|v, _, w, cx| {
                                let before = v
                                    .media
                                    .as_ref()
                                    .and_then(|p| p.items.last())
                                    .map(|p| p.id.clone());
                                v.gallery_page(before, w, cx);
                            })),
                    )
                })
                .child(
                    Button::new("clear-media")
                        .ghost()
                        .compact()
                        .label(crate::tr::clear_cache())
                        .on_click(cx.listener(|v, _, w, cx| {
                            let Some(s) = v.session.clone() else { return };
                            v.run(
                                w,
                                cx,
                                move || s.clear_media_cache(),
                                |v, _, _, cx| {
                                    if let Some(p) = &mut v.media {
                                        p.image = None;
                                        v.images.clear(cx);

                                        #[cfg(target_os = "macos")]
                                        {
                                            p.video = None;
                                        }
                                        p.playing = None;
                                        p.status = crate::tr::attachment_cache_cleared()
                                    }
                                },
                            );
                        })),
                ),
        )
        .when(!p.status.is_empty(), |d| d.child(p.status))
        .child(
            div()
                .id("gallery")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .children([true, false].into_iter().map(|visual| {
                    let items = p.items.iter().enumerate().filter(move |(_, post)| {
                        matches!(
                            post.media,
                            Some(MediaKind::Photo | MediaKind::Sticker | MediaKind::Video)
                        ) == visual
                    });
                    div()
                        .flex()
                        .flex_wrap()
                        .items_start()
                        .gap_3()
                        .when(!visual, |d| d.mt_3())
                        .children(items.map(|(index, post)| {
                            let target = post.id.clone();
                            let name = post.filename.clone().unwrap_or_else(|| "attachment".into());
                            div()
                                .flex()
                                .flex_col()
                                .gap_1()
                                .w(px(240.))
                                .max_w_full()
                                .rounded_xl()
                                .bg(tone(0xffffff))
                                .p_2()
                                .children(self.inline_media(post, cx))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_1()
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .truncate()
                                                .text_xs()
                                                .text_color(tone(0x56728c))
                                                .child(self.sender_name(&post.sender)),
                                        )
                                        .child(
                                            view::tool(
                                                ("save-media", index),
                                                include_bytes!("icons/download.svg"),
                                                tr::save_as(),
                                            )
                                            .on_click(
                                                cx.listener(move |v, _, w, cx| {
                                                    v.export_file(target.clone(), &name, w, cx)
                                                }),
                                            ),
                                        ),
                                )
                        }))
                })),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{MediaKind, player_suffix};
    #[cfg(feature = "desktop-tests")]
    #[test]
    fn composer_attachments_and_voice_button_follow_the_draft() {
        use super::Messenger;
        use gpui_kit::{TestAppContext, test::TestWindowExt};
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let (view, cx) = app.add_window_view(|w, cx| {
            let mut v = Messenger::new(w, cx);
            v.preview = true;
            v.current = Some(crate::view::tests::room());
            v
        });
        cx.update(|w, cx| {
            let draft = view.read(cx).draft.clone();
            let mut bounds = None;
            for (text, empty) in [("", true), ("draft", false), ("  ", true), ("draft", false)] {
                draft.update(cx, |f, cx| f.set_value(text, w, cx));
                w.render_frame(cx);
                assert_eq!(w.try_find("record").is_some(), empty);
                assert_eq!(w.try_find("send").is_some(), !empty);
                let button = w.find(if empty { "record" } else { "send" }).bounds();
                assert_eq!(*bounds.get_or_insert(button), button);
            }
            assert!(w.try_find("new-poll").is_none());
            w.click("pick-file", cx);
            w.render_frame(cx);
            assert!(view.read(cx).media.is_none());
            assert!(w.find("popup-menu").bounds().origin.y < w.find("pick-file").bounds().origin.y);
            for _ in 0..3 {
                w.press("down", cx);
            }
            w.press("enter", cx);
        });
        cx.run_until_parked();
        cx.update(|w, cx| {
            w.render_frame(cx);
            assert!(view.read(cx).poll_draft.is_some());
            assert_eq!(view.read(cx).draft.read(cx).value().as_ref(), "draft");
        });
    }

    #[cfg(feature = "desktop-tests")]
    #[test]
    fn closing_media_drops_the_location_and_temporary_playback_copy() {
        use super::Messenger;
        use gpui_kit::{TestAppContext, test::TestWindowExt};
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let file = tempfile::NamedTempFile::new().unwrap();
        let path = file.path().to_owned();
        let (view, cx) = app.add_window_view(|window, cx| {
            let mut view = Messenger::new(window, cx);
            view.restored = true;
            let mut panel = Messenger::media_panel(window, cx);
            panel.playing = Some(file);
            panel
                .point
                .update(cx, |field, cx| field.set_value("55, 37", window, cx));
            view.media = Some(panel);
            view
        });
        cx.update(|window, cx| {
            window.render_frame(cx);
            for id in ["location", "record", "sticker", "clear-media"] {
                assert!(window.try_find(id).is_some(), "{id}");
            }
            window.click("close-media", cx);
            assert!(view.read(cx).media.is_none());
            assert!(!path.exists());
        });
    }

    #[test]
    fn video_rejects_audio_disguised_as_a_movie() {
        for data in [b"RIFF1234WAVE".as_slice(), b"OggS", b"ID3"] {
            assert!(player_suffix(MediaKind::Video, data).is_err());
        }
    }

    #[test]
    fn only_known_media_headers_can_open_an_external_player() {
        assert_eq!(
            player_suffix(MediaKind::Voice, b"RIFF1234WAVE").unwrap(),
            ".wav"
        );
        assert_eq!(
            player_suffix(MediaKind::Video, b"0000ftypisom").unwrap(),
            ".mp4"
        );
        for bad in [b"MZ".as_slice(), b"RIFF1234", b"", b"#!/bin/sh"] {
            assert!(player_suffix(MediaKind::Audio, bad).is_err());
        }
    }
}
