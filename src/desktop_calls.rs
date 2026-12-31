use super::*;
use element_native::{CallInfo, CallPhase};
use gpui_kit::base::Disableable;

impl Messenger {
    pub(super) fn current_call(&self) -> Option<CallInfo> {
        self.session.as_ref()?.call_info()
    }

    #[cfg(target_os = "macos")]
    pub(super) fn follow_call_chat(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some((id, room)) = self.session.as_ref().and_then(|s| s.take_call_chat()) else {
            return;
        };
        if self.privacy.locked
            || self.busy
            || self.changing_account
            || self.profiles.visible()
            || self.media.is_some()
            || self.poll_draft.is_some()
            || self.editing.is_some()
            || self.forward.is_some()
            || self.panel != Panel::Chats
        {
            return;
        }
        if self.current.as_ref().is_none_or(|c| c.id != room)
            || self.rooms_only
            || self.thread.is_some()
        {
            let Some(chat) = self.rooms.iter().find(|c| c.id == room).cloned() else {
                return;
            };
            self.open(chat, w, cx);
        }
        if self.current.as_ref().is_some_and(|c| c.id == room)
            && let Some(session) = &self.session
        {
            session.minimize_call(&id);
            cx.activate(true);
            w.activate_window();
        }
    }

    pub(super) fn stop_call(&self) {
        if let Some(session) = &self.session
            && let Some(call) = session.call_info()
        {
            session.end_call(call.id);
        }
    }

    pub(super) fn offer_call(
        &mut self,
        video: bool,
        incoming: Option<CallInfo>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(session) = self.session.clone() else {
            return;
        };
        let Some(room) = incoming
            .as_ref()
            .map(|c| &c.room)
            .or_else(|| self.current.as_ref().map(|c| &c.id))
            .cloned()
        else {
            return;
        };
        if self.busy || self.inline_recording() {
            return;
        }
        #[cfg(target_os = "macos")]
        {
            if self.privacy.locked {
                return;
            }
            let title = self
                .rooms
                .iter()
                .find(|c| c.id == room)
                .map(|c| c.title.clone())
                .unwrap_or_else(|| room.clone());
            self.player = None;
            let avatar = self.images.call_avatar(&room);
            if let Err(error) =
                session.start_macos_call(room, title, avatar, video, incoming.map(|c| c.id))
            {
                self.error = Some(error);
            }
            cx.notify();
            let _ = w;
        }
        #[cfg(not(target_os = "macos"))]
        {
            let label = if video {
                tr::video_call()
            } else {
                tr::voice_call()
            };
            let epoch = self.account_epoch;
            let answer = w.prompt(
                PromptLevel::Info,
                label,
                Some(tr::call_privacy()),
                &[tr::cancel(), tr::open()],
                cx,
            );
            cx.spawn_in(w, async move |this, cx| {
                if !matches!(answer.await, Ok(1)) {
                    return;
                }
                let _ = this.update_in(cx, |v, w, cx| {
                    if v.account_epoch != epoch
                        || v.privacy.locked
                        || !v.session.as_ref().is_some_and(|s| Arc::ptr_eq(s, &session))
                    {
                        return;
                    }
                    v.player = None;
                    v.run(
                        w,
                        cx,
                        move || session.start_call(room, video, incoming.map(|c| c.id)),
                        |v, launch, _, cx| {
                            if v.privacy.locked || open::that_detached(&launch.url).is_err() {
                                if let Some(session) = &v.session {
                                    session.end_call(launch.id);
                                }
                                v.error = Some(ChatError::Call);
                            }
                            cx.notify();
                        },
                    );
                });
            })
            .detach();
        }
    }

    pub(super) fn call_banner(&self, call: CallInfo, _width: f32, cx: &Context<Self>) -> Div {
        let chat = self.rooms.iter().find(|c| c.id == call.room);
        let name = chat.map(|c| c.title.as_str()).unwrap_or("Federra");
        let label = match call.phase {
            #[cfg(target_os = "macos")]
            CallPhase::Incoming if call.video => tr::focus_incoming(),
            CallPhase::Incoming => tr::incoming_call(),
            CallPhase::Outgoing | CallPhase::Connecting => tr::call_connecting(),
            #[cfg(target_os = "macos")]
            CallPhase::Active
                if self
                    .session
                    .as_ref()
                    .is_some_and(|s| s.call_remote_video(&call.id)) =>
            {
                tr::video_call()
            }
            CallPhase::Active => {
                if call.video {
                    tr::video_call()
                } else {
                    tr::voice_call()
                }
            }
            CallPhase::Reconnecting => tr::call_reconnecting(),
            CallPhase::Declined => tr::call_declined(),
            CallPhase::Untrusted => tr::unsigned_devices_detected_keys_are_withheld_in(),
            #[cfg(not(target_os = "macos"))]
            CallPhase::Failed => tr::call_unavailable(),
            #[cfg(target_os = "macos")]
            CallPhase::Failed => tr::native_call_media(),
            CallPhase::Missed => tr::call_missed(),
            CallPhase::Ended => tr::call_ended(),
        };
        let microphone = self
            .session
            .as_ref()
            .and_then(|s| s.call_microphone(&call.id));
        let room = call.room.clone();
        let focus_id = call.id.clone();
        let mic_id = call.id.clone();
        let incoming = call.phase == CallPhase::Incoming;
        let id = call.id.clone();
        let active = matches!(
            call.phase,
            CallPhase::Incoming
                | CallPhase::Outgoing
                | CallPhase::Connecting
                | CallPhase::Active
                | CallPhase::Reconnecting
        );
        #[cfg(target_os = "macos")]
        {
            let sharing = self.session.as_ref().is_some_and(|s| s.call_sharing(&id));
            let label = self
                .session
                .as_ref()
                .and_then(|s| s.call_problem(&id))
                .unwrap_or_else(|| label.to_owned());
            let label = if sharing {
                format!("{} · {}", tr::focus_share(), label)
            } else {
                label
            };
            let narrow = _width < 550.;
            let mut banner = div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(8.))
                .mx(px(12.))
                .mt(px(12.))
                .p(px(13.))
                .rounded(px(16.))
                .bg(rgb(0x192637))
                .text_color(rgb(0xffffff))
                .text_size(px(14.))
                .shadow(vec![
                    BoxShadow::new(px(0.), px(6.), rgba(0x14284b30).into()).blur_radius(px(18.)),
                ])
                .when(narrow, |d| d.flex_col().items_start());
            let who = div()
                .flex()
                .items_center()
                .gap(px(8.))
                .min_w_0()
                .map(|d| if narrow { d.w_full() } else { d.flex_1() })
                .when_some(chat, |d, chat| d.child(self.avatar(chat, 40., cx)))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(
                            div()
                                .truncate()
                                .font_weight(FontWeight::BOLD)
                                .child(name.to_owned()),
                        )
                        .child(
                            div()
                                .when(call.phase != CallPhase::Failed, |d| d.truncate())
                                .text_size(px(12.))
                                .text_color(rgb(0xccd8e9))
                                .child(label),
                        ),
                )
                .when(call.phase == CallPhase::Active, |d| {
                    d.child(format!("{:02}:{:02}", call.seconds / 60, call.seconds % 60))
                });
            banner = banner.child(who);
            if !active {
                return banner;
            }
            let button = |key: &'static str, color, hover| {
                Button::new(key)
                    .compact()
                    .rounded_full()
                    .bg(rgb(color))
                    .text_color(rgb(0xffffff))
                    .h(px(37.))
                    .min_w(px(39.))
                    .px(px(10.))
                    .custom(
                        ButtonCustomVariant::new(cx)
                            .foreground(rgb(0xffffff).into())
                            .hover(rgb(hover).into())
                            .active(rgb(hover).into()),
                    )
            };
            let blue = |key| button(key, 0x0071e9, 0x0759b1);
            let plain = |key| button(key, 0x364354, 0x48576b);
            let icon = |data: &'static [u8]| component::Icon::default().data(data);
            let mut actions = div()
                .flex()
                .items_center()
                .gap(px(8.))
                .flex_none()
                .when(narrow, |d| d.w_full().justify_end().flex_wrap());
            if let Some(service) = self
                .session
                .as_ref()
                .and_then(|s| s.call_service_request(id.clone()))
            {
                let attempt = id.clone();
                banner = banner
                    .flex_col()
                    .items_start()
                    .child(tr::native_call_service())
                    .child(service.clone());
                actions = actions.child(blue("approve-service").label(tr::accept()).on_click(
                    cx.listener(move |v, _, _, cx| {
                        if !v.privacy.locked
                            && let Some(s) = &v.session
                        {
                            s.approve_call_service(attempt.clone(), service.clone());
                            cx.notify();
                        }
                    }),
                ));
            } else if incoming {
                let disabled = self.busy || self.inline_recording();
                if call.video {
                    let audio = call.clone();
                    actions = actions.child(
                        plain("accept-audio")
                            .label(tr::focus_audio())
                            .icon(icon(include_bytes!("icons/mic.svg")))
                            .disabled(disabled)
                            .on_click(cx.listener(move |v, _, w, cx| {
                                v.offer_call(false, Some(audio.clone()), w, cx)
                            })),
                    );
                }
                actions = actions.child(
                    blue("accept-call")
                        .label(if call.video {
                            tr::focus_video()
                        } else {
                            tr::accept()
                        })
                        .icon(icon(if call.video {
                            include_bytes!("icons/video.svg")
                        } else {
                            include_bytes!("icons/mic.svg")
                        }))
                        .disabled(disabled)
                        .on_click(cx.listener(move |v, _, w, cx| {
                            v.offer_call(call.video, Some(call.clone()), w, cx)
                        })),
                );
            } else {
                if self.current.as_ref().is_none_or(|c| c.id != room) || self.rooms_only {
                    actions = actions.child(
                        plain("call-chat")
                            .icon(icon(include_bytes!("icons/message-circle.svg")))
                            .tooltip(tr::open_chat())
                            .on_click(cx.listener(move |v, _, w, cx| {
                                if let Some(chat) = v.rooms.iter().find(|c| c.id == room).cloned() {
                                    v.open(chat, w, cx);
                                }
                            })),
                    );
                }
                if sharing {
                    let share_id = id.clone();
                    actions = actions.child(
                        blue("stop-share")
                            .label(tr::focus_stop())
                            .tooltip(tr::stop_screen_share())
                            .on_click(cx.listener(move |v, _, _, _| {
                                if let Some(s) = &v.session {
                                    s.stop_call_share(&share_id);
                                }
                            })),
                    );
                }
                if let Some(enabled) = microphone {
                    actions = actions.child(
                        plain("call-mic")
                            .icon(icon(if enabled {
                                include_bytes!("icons/mic.svg")
                            } else {
                                MIC_OFF
                            }))
                            .tooltip(if enabled {
                                tr::call_mic_off()
                            } else {
                                tr::call_mic_on()
                            })
                            .on_click(cx.listener(move |v, _, _, _| {
                                if let Some(s) = &v.session {
                                    s.set_call_microphone(&mic_id, !enabled);
                                }
                            })),
                    );
                }
                actions = actions.child(blue("call-tab").label(tr::return_to_call()).on_click(
                    cx.listener(move |v, _, _, _| {
                        if let Some(s) = &v.session {
                            s.focus_call(&focus_id);
                        }
                    }),
                ));
            }
            banner.child(
                actions.child(
                    button("end-call", 0xdf2635, 0xb41a2d)
                        .icon(icon(END))
                        .tooltip(if incoming {
                            tr::decline()
                        } else {
                            tr::end_call()
                        })
                        .on_click(cx.listener(move |v, _, _, cx| {
                            if let Some(s) = &v.session {
                                s.end_call(id.clone());
                                cx.notify();
                            }
                        })),
                ),
            )
        }
        #[cfg(not(target_os = "macos"))]
        div()
            .flex()
            .items_center()
            .gap_2()
            .px_3()
            .py_2()
            .bg(tone(0xeff4f9))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .child(format!("{name} · {label}")),
            )
            .when(call.phase == CallPhase::Active, |d| {
                d.child(format!("{}:{:02}", call.seconds / 60, call.seconds % 60))
            })
            .when(active && !incoming, |d| {
                d.when(self.current.as_ref().is_none_or(|c| c.id != room), |d| {
                    d.child(
                        Button::new("call-chat")
                            .compact()
                            .label(tr::open_chat())
                            .on_click(cx.listener(move |v, _, w, cx| {
                                if let Some(chat) = v.rooms.iter().find(|c| c.id == room).cloned() {
                                    v.open(chat, w, cx);
                                }
                            })),
                    )
                })
                .when_some(microphone, |d, enabled| {
                    d.child(
                        Button::new("call-mic")
                            .compact()
                            .label(if enabled {
                                tr::call_mic_off()
                            } else {
                                tr::call_mic_on()
                            })
                            .on_click(cx.listener(move |v, _, _, _| {
                                if let Some(s) = &v.session {
                                    s.set_call_microphone(&mic_id, !enabled);
                                }
                            })),
                    )
                })
                .child(
                    Button::new("call-tab")
                        .compact()
                        .label(tr::return_to_browser())
                        .on_click(cx.listener(move |v, _, _, _| {
                            if let Some(s) = &v.session {
                                s.focus_call(&focus_id);
                            }
                        })),
                )
            })
            .when(incoming, |d| {
                d.child(
                    Button::new("accept-call")
                        .compact()
                        .primary()
                        .label(tr::accept())
                        .disabled(self.busy || self.inline_recording())
                        .on_click(cx.listener(move |v, _, w, cx| {
                            v.offer_call(call.video, Some(call.clone()), w, cx)
                        })),
                )
            })
            .when(active, |d| {
                d.child(
                    Button::new("end-call")
                        .compact()
                        .label(if incoming {
                            tr::decline()
                        } else {
                            tr::end_call()
                        })
                        .on_click(cx.listener(move |v, _, _, cx| {
                            if let Some(s) = &v.session {
                                s.end_call(id.clone());
                                cx.notify();
                            }
                        })),
                )
            })
    }
}

#[cfg(target_os = "macos")]
const MIC_OFF: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="2" stroke-linecap="round"><path d="M3 3l18 18M9 4a3 3 0 0 1 6 1v6M9 9v3a3 3 0 0 0 4 3M5 10v2a7 7 0 0 0 11 6M19 10v2l-.3 2M12 19v3"/></svg>"#;
#[cfg(target_os = "macos")]
const END: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="2" stroke-linejoin="round"><path d="M2 16q-1-2 0-4Q12 2 22 12q1 2 0 4l-5-1-1-4q-4-1-8 0l-1 4Z"/></svg>"#;
