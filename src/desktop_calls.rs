use super::*;
use element_native::{CallInfo, CallPhase};
use gpui_kit::base::Disableable;

impl Messenger {
    pub(super) fn current_call(&self) -> Option<CallInfo> {
        self.session.as_ref()?.call_info()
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
            if let Err(error) = session.start_macos_call(room, title, video, incoming.map(|c| c.id))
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

    pub(super) fn call_banner(&self, call: CallInfo, cx: &Context<Self>) -> Div {
        let name = self
            .rooms
            .iter()
            .find(|c| c.id == call.room)
            .map(|c| c.title.as_str())
            .unwrap_or("Federra");
        let label = match call.phase {
            CallPhase::Incoming => tr::incoming_call(),
            CallPhase::Outgoing | CallPhase::Connecting => tr::call_connecting(),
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
        #[cfg(target_os = "macos")]
        let label = self
            .session
            .as_ref()
            .and_then(|s| s.call_problem(&call.id))
            .unwrap_or(label);
        #[cfg(target_os = "macos")]
        let restore = tr::return_to_call();
        #[cfg(not(target_os = "macos"))]
        let restore = tr::return_to_browser();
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
                        .label(restore)
                        .on_click(cx.listener(move |v, _, _, _| {
                            if let Some(s) = &v.session {
                                s.focus_call(&focus_id);
                            }
                        })),
                )
            })
            .when(incoming, |d| {
                #[cfg(target_os = "macos")]
                let d = d.when(call.video, |d| {
                    let audio = call.clone();
                    d.child(
                        Button::new("accept-audio")
                            .compact()
                            .label(tr::voice_call())
                            .disabled(self.busy || self.inline_recording())
                            .on_click(cx.listener(move |v, _, w, cx| {
                                v.offer_call(false, Some(audio.clone()), w, cx)
                            })),
                    )
                });
                d.child(
                    Button::new("accept-call")
                        .compact()
                        .primary()
                        .label(if cfg!(target_os = "macos") && call.video {
                            tr::video_call()
                        } else {
                            tr::accept()
                        })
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
