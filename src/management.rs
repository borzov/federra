use super::*;
mod spaces;
pub(crate) mod workspace;
use element_native::{Choice, GroupPermissions, Manage, Management};
use gpui_kit::base::Disableable;

struct GroupEditor {
    focus: FocusHandle,
    chat: Chat,
    name: Option<Entity<InputState>>,
    topic: Option<Entity<TextareaState>>,
    photo: Option<Arc<Image>>,
}

struct ContactCheck {
    user: String,
    flow: Arc<element_native::DeviceCheck>,
    state: element_native::CheckState,
    _watch: Task<()>,
}

impl Drop for ContactCheck {
    fn drop(&mut self) {
        self.flow.answer(element_native::CheckAnswer::Cancel);
    }
}

#[derive(Default)]
pub(super) struct Manager {
    pages: Vec<(Manage, Management)>,
    pub(super) scroll: ScrollHandle,
    history: Vec<(ScrollHandle, usize)>,
    selected_row: Option<usize>,
    restored_row: Option<(usize, FocusHandle)>,
    pub(super) from_settings: Option<Panel>,
    pub(super) rights: GroupPermissions,
    editor: Option<GroupEditor>,
    contacts: Option<Vec<element_native::InviteContact>>,
    pub(super) invite_sent: Option<std::time::Instant>,
    pending: Option<(Choice, Option<Entity<InputState>>)>,
    extra_fields: Vec<(&'static str, Entity<InputState>)>,
    wait_until: Option<(Manage, std::time::Instant)>,
    pub(super) chats_only: bool,
    pub(super) refresh_parent: Option<String>,
    workspace: workspace::SpaceView,
    contact_verified: Option<(String, bool)>,
    contact_check: Option<ContactCheck>,
}

impl Manager {
    fn push(&mut self) {
        if let Some(i) = self.selected_row.take() {
            self.history.push((std::mem::take(&mut self.scroll), i));
            self.restored_row = None;
        }
    }
}

impl Messenger {
    pub(super) fn unsigned_members(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(chat) = &self.current else { return };
        if self.busy
            || self.panel != Panel::Chats
            || !chat.encrypted
            || self.people.trust.unsigned_users.is_empty()
        {
            return;
        }
        let id = chat.id.clone();
        let status = tr::has_an_unsigned_device();
        let mut rows: Vec<_> = self
            .people
            .trust
            .unsigned_users
            .iter()
            .map(|user| Choice {
                member: None,
                label: format!("{} · {user} · {status}", self.sender_name(user)),
                action: Manage::Member {
                    id: id.clone(),
                    user: user.clone(),
                },
                prompt: None,
                confirmation: None,
            })
            .collect();
        rows.sort_by(|a, b| a.label.cmp(&b.label));
        self.manager = Default::default();
        self.manager.pages.push((
            Manage::Members { id },
            Management {
                space: None,
                title: status.into(),
                rows,
            },
        ));
        self.panel = Panel::Manage;
        self.drawer_focus.focus(w, cx);
        cx.notify();
    }

    pub(super) fn group_editing(&self) -> bool {
        self.manager.editor.is_some()
    }

    pub(super) fn load_menu_rights(&mut self, id: String, w: &mut Window, cx: &mut Context<Self>) {
        self.manager.rights = GroupPermissions::default();
        let Some(s) = self.session.clone() else {
            return;
        };
        cx.spawn_in(w, async move |this, cx| {
            let room = id.clone();
            let rights = cx
                .background_spawn(async move { s.group_permissions(&room) })
                .await;
            let _ = this.update_in(cx, |v, _, cx| {
                if v.panel == Panel::Chats
                    && v.room_menu
                        .as_ref()
                        .is_some_and(|(target, _)| target == &id)
                {
                    v.manager.rights = rights.unwrap_or_default();
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(super) fn can_edit_group(&self, chat: &Chat) -> bool {
        let rights = self.manager.rights;
        !chat.direct
            && !chat.space
            && !chat.invited
            && (rights.name || rights.avatar || rights.topic)
    }

    pub(super) fn edit_group(&mut self, chat: Chat, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy || !self.can_edit_group(&chat) {
            return;
        }
        let rights = self.manager.rights;
        let focus = cx.focus_handle();
        let name = rights.name.then(|| {
            let input = cx.new(|cx| InputState::new(w, cx));
            input.update(cx, |field, cx| {
                field.set_value(chat.title.clone(), w, cx);
                field.focus(w, cx);
            });
            input
        });
        let topic = rights.topic.then(|| {
            let input = cx.new(|cx| TextareaState::new(w, cx).auto_grow(3, 6));
            input.update(cx, |field, cx| {
                field.set_value(chat.topic.clone().unwrap_or_default(), w, cx);
                if name.is_none() {
                    field.focus(w, cx);
                }
            });
            input
        });
        if name.is_none() && topic.is_none() {
            focus.focus(w, cx);
        }
        self.error = None;
        self.manager.editor = Some(GroupEditor {
            focus,
            chat,
            name,
            topic,
            photo: None,
        });
        cx.notify();
    }

    pub(super) fn cancel_group_edit(&mut self, w: &mut Window, cx: &mut Context<Self>) -> bool {
        if !self.group_editing() {
            return false;
        }
        if !self.busy {
            self.manager.editor = None;
            self.error = None;
            if self.panel == Panel::Chats {
                self.focus_composer(w, cx);
            } else {
                self.drawer_focus.focus(w, cx);
            }
            cx.notify();
        }
        true
    }

    fn pick_group_photo(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy || !self.manager.rights.avatar {
            return;
        }
        let picker = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(tr::choose_group_photo().into()),
        });
        self.busy = true;
        cx.notify();
        cx.spawn_in(w, async move |this, cx| {
            let result = match picker.await {
                Ok(Ok(Some(mut paths))) => {
                    cx.background_spawn(async move {
                        let path = paths.pop().ok_or(ChatError::Attachment)?;
                        element_native::PreparedFile::from_path(&path)?
                            .preview()
                            .map(Some)
                    })
                    .await
                }
                Ok(Ok(None)) => Ok(None),
                _ => Err(ChatError::Attachment),
            };
            let _ = this.update_in(cx, |v, _, cx| {
                v.busy = false;
                if let Some(editor) = &mut v.manager.editor {
                    match result {
                        Ok(Some(bytes)) => {
                            editor.photo =
                                Some(Arc::new(Image::from_bytes(ImageFormat::Png, bytes)));
                            v.error = None;
                        }
                        Ok(None) => {}
                        Err(error) => v.error = Some(error),
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn save_group(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let (Some(s), Some(editor)) = (self.session.clone(), self.manager.editor.as_ref()) else {
            return;
        };
        let id = editor.chat.id.clone();
        let name = editor
            .name
            .as_ref()
            .map(|input| input.read(cx).value().trim().to_owned())
            .filter(|value| value != editor.chat.title.trim());
        let photo = editor.photo.clone();
        let topic = editor
            .topic
            .as_ref()
            .map(|input| input.read(cx).value().to_string())
            .filter(|value| value != editor.chat.topic.as_deref().unwrap_or_default());
        self.run(
            w,
            cx,
            move || {
                if let Some(title) = &name {
                    s.manage(Manage::Rename { id: id.clone() }, title.clone())?;
                }
                let upload = photo
                    .as_ref()
                    .map_or(Ok(()), |image| s.set_group_photo(&id, &image.bytes));
                let uploaded = photo.is_some() && upload.is_ok();
                let result =
                    upload.and_then(|_| topic.map_or(Ok(()), |text| s.set_group_topic(&id, &text)));
                Ok((id, name, uploaded, result))
            },
            |v, (id, name, uploaded, result), w, cx| {
                if let Some(editor) = &mut v.manager.editor {
                    if let Some(name) = name {
                        editor.chat.title = name;
                    }
                    if uploaded {
                        editor.photo = None;
                        v.images.clear_avatar(Some(id), cx);
                    }
                }
                match result {
                    Ok(()) => {
                        v.cancel_group_edit(w, cx);
                        if v.in_settings {
                            cx.emit(settings::Change::RefreshRooms);
                        }
                    }
                    Err(err) => v.error = Some(err),
                }
                v.refresh(w, cx);
            },
        );
    }

    pub(super) fn group_editor(&self, cx: &Context<Self>) -> Option<Div> {
        let editor = self.manager.editor.as_ref()?;
        let description = tr::group_description();
        let name_val = editor
            .name
            .as_ref()
            .map(|input| input.read(cx).value().trim().to_owned());
        let name_valid = name_val.as_deref().is_none_or(|v| !v.is_empty());
        let dirty = name_val
            .as_deref()
            .is_some_and(|v| v != editor.chat.title.trim())
            || editor.photo.is_some()
            || editor.topic.as_ref().is_some_and(|input| {
                input.read(cx).value().as_ref() != editor.chat.topic.as_deref().unwrap_or_default()
            });
        let body = div()
            .id("group-editor")
            .test_support()
            .track_focus(&editor.focus)
            .w(px(400.))
            .max_w_full()
            .max_h_full()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap_3()
            .p_4()
            .rounded(px(14.))
            .border_1()
            .border_color(appearance::surface_border())
            .shadow_lg()
            .bg(tone(0xffffff))
            .child(
                div()
                    .text_lg()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(tr::edit_group()),
            )
            .child(
                div()
                    .flex()
                    .gap_3()
                    .items_center()
                    .child(match editor.photo.clone() {
                        Some(image) => img(image)
                            .size(px(56.))
                            .object_fit(ObjectFit::Cover)
                            .rounded_full()
                            .into_any_element(),
                        None => self.avatar(&editor.chat, 56., cx).into_any_element(),
                    })
                    .child(div().flex_1().truncate().child(editor.chat.title.clone())),
            )
            .when(self.manager.rights.avatar, |d| {
                d.child(
                    Button::new("group-photo")
                        .label(tr::choose_photo())
                        .disabled(self.busy)
                        .on_click(cx.listener(|v, _, w, cx| v.pick_group_photo(w, cx))),
                )
            })
            .when_some(editor.name.as_ref(), |d, input| {
                let label = tr::group_name();
                d.child(label)
                    .child(Input::new(input).aria_label(label).disabled(self.busy))
            })
            .when_some(editor.topic.as_ref(), |d, input| {
                d.child(description).child(
                    Textarea::new(input)
                        .aria_label(description)
                        .disabled(self.busy),
                )
            })
            .child(
                div()
                    .text_sm()
                    .text_color(tone(0x567085))
                    .child(tr::group_details_are_not_end_to_end()),
            )
            .children(self.error_banner())
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap_2()
                    .child(
                        Button::new("cancel-group")
                            .label(tr::cancel())
                            .disabled(self.busy)
                            .on_click(cx.listener(|v, _, w, cx| {
                                v.cancel_group_edit(w, cx);
                            })),
                    )
                    .child(
                        Button::new("save-group")
                            .primary()
                            .label(tr::save())
                            .disabled(self.busy || !dirty || !name_valid)
                            .on_click(cx.listener(|v, _, w, cx| v.save_group(w, cx))),
                    ),
            );
        Some(
            div()
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .occlude()
                .tab_group()
                .bg(appearance::scrim())
                .child(body),
        )
    }

    fn open_managed_chat(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(c) = self
            .rooms
            .iter()
            .find(|c| c.id == id && !c.invited && !c.space)
            .cloned()
        {
            let mut previous = std::mem::take(&mut self.manager);
            if let Some(i) = previous.selected_row.take() {
                previous.restored_row = Some((i, cx.focus_handle()));
            }
            self.panel = Panel::Chats;
            self.open(c, w, cx);
            if previous.in_spaces() {
                self.space_return = Some(previous);
            }
        } else {
            self.error = Some(ChatError::MissingRoom);
        }
        cx.notify();
    }

    pub(super) fn manage(
        &mut self,
        action: Manage,
        text: String,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy
            || self.privacy.locked
            || self
                .manager
                .wait_until
                .as_ref()
                .is_some_and(|(a, t)| a == &action && *t > std::time::Instant::now())
        {
            return;
        }
        #[cfg(feature = "desktop-tests")]
        if self.preview && self.session.is_none() && self.manager.workspace.stage_two {
            self.stage_response(&action, w, cx);
            return;
        }
        let Some(s) = self.session.clone() else {
            return;
        };
        if action == Manage::Avatar && text.is_empty() {
            let picker = cx.prompt_for_paths(PathPromptOptions {
                files: true,
                directories: false,
                multiple: false,
                prompt: Some(crate::tr::publish_profile_photo().into()),
            });
            cx.spawn_in(w, async move |this, cx| {
                let result = picker.await;
                let _ = this.update_in(cx, |v, w, cx| {
                    if !v
                        .session
                        .as_ref()
                        .is_some_and(|active| Arc::ptr_eq(active, &s))
                        || v.connection == Some(Connection::Expired)
                        || !v
                            .manager
                            .pending
                            .as_ref()
                            .is_some_and(|(choice, _)| choice.action == Manage::Avatar)
                    {
                        return;
                    }
                    match result {
                        Ok(Ok(Some(paths))) => {
                            if let Some(path) = paths.first().and_then(|p| p.to_str()) {
                                v.manage(Manage::Avatar, path.into(), w, cx);
                            }
                        }
                        Ok(Ok(None)) => {}
                        _ => {
                            v.error = Some(ChatError::Attachment);
                            cx.notify();
                        }
                    }
                });
            })
            .detach();
            return;
        }
        if let Manage::External { url } = action {
            self.manager.pending = None;
            cx.open_url(&url);
            cx.notify();
            return;
        }
        if let Manage::Direct { user } = action {
            self.run(
                w,
                cx,
                move || Ok((s.start_chat(user, None)?, s.cached_chats()?)),
                |v, (id, rooms), w, cx| {
                    v.replace_rooms(rooms);
                    v.open_managed_chat(&id, w, cx);
                },
            );
            return;
        }
        if let Manage::Open { id } = action {
            self.open_managed_chat(&id, w, cx);
            return;
        }
        self.manager.workspace.retry = None;
        let route = action.clone();
        let profile_changed = matches!(
            action,
            Manage::Avatar | Manage::RemoveAvatar | Manage::RenameProfile
        );
        let origin = self.panel;
        self.run(
            w,
            cx,
            move || {
                let mut page = s.manage(action, text);
                if let Ok(p) = &mut page
                    && let Some(card) = &p.space
                    && card.is_space
                    && card.membership != "join"
                    && (card.membership == "invite" || card.access == "public")
                    && let Some(i) = p
                        .rows
                        .iter()
                        .position(|r| matches!(r.action, Manage::Children { next: None, .. }))
                    && let Ok(children) = s.manage(p.rows[i].action.clone(), String::new())
                {
                    p.rows.splice(i..=i, children.rows);
                }
                let rooms = page
                    .as_ref()
                    .ok()
                    .filter(|p| {
                        matches!(
                            p.rows.as_slice(),
                            [Choice {
                                action: Manage::Open { .. },
                                ..
                            }]
                        )
                    })
                    .and_then(|_| s.cached_chats().ok());
                Ok((page, rooms))
            },
            move |v, (result, rooms), w, cx| {
                if v.privacy.locked || v.panel != origin {
                    return;
                }
                let mut page = match result {
                    Ok(page) => page,
                    Err(error) => return v.management_failed(&route, error, w, cx),
                };
                if let Some(rooms) = rooms {
                    v.replace_rooms(rooms);
                }
                if let Some(card) = &page.space {
                    v.load_space_cover(card.id.clone(), cx);
                }
                if v.manager.merge_page(&route, &page) {
                    cx.notify();
                    return;
                }
                if v.commit_space_page(&route, &mut page, w, cx) {
                    v.trim_sheets();
                    return;
                }
                if profile_changed {
                    v.images.clear_avatar(None, cx);
                    if v.in_settings {
                        cx.emit(settings::Change::ProfileChanged);
                    }
                }
                if matches!(route, Manage::Invite { .. }) {
                    v.invite_succeeded(w, cx);
                    return;
                }
                if v.manager.pending.take().is_none() {
                    v.manager.push();
                } else {
                    v.manager.scroll = Default::default();
                }
                if v.panel != Panel::Manage {
                    v.manager.from_settings =
                        matches!(v.panel, Panel::General | Panel::Account).then_some(v.panel);
                }
                v.panel = Panel::Manage;
                v.drawer_focus.focus(w, cx);
                if page.rows.is_empty() {
                    if v.in_settings
                        && let Some(parent) = v.manager.from_settings
                    {
                        v.manager = Default::default();
                        v.panel = parent;
                        cx.notify();
                        return;
                    }
                    v.manager.pages.clear();
                    v.manager.history.clear();
                    v.refresh(w, cx);
                }
                let member_user = match &route {
                    Manage::Member { user, .. } => Some(user.clone()),
                    _ => None,
                };
                v.manager.contact_check = None;
                v.manager.contact_verified = None;
                v.manager.pages.push((route, page));
                if let Some(user) = member_user {
                    v.load_contact_verified(user, w, cx);
                }
            },
        );
    }

    fn load_contact_verified(&mut self, user: String, w: &mut Window, cx: &mut Context<Self>) {
        let Some(session) = self.session.clone() else {
            return;
        };
        let expected_session = session.clone();
        let target = user.clone();
        cx.spawn_in(w, async move |this, cx| {
            let verified = cx
                .background_spawn(async move { session.user_verified(user) })
                .await;
            if let Some(verified) = verified {
                let _ = this.update_in(cx, |v, _, cx| {
                    if v.session
                        .as_ref()
                        .is_some_and(|s| Arc::ptr_eq(s, &expected_session))
                        && v.manager.pages.last().is_some_and(
                            |(r, _)| matches!(r, Manage::Member { user, .. } if user == &target),
                        )
                    {
                        v.manager.contact_verified = Some((target, verified));
                        cx.notify();
                    }
                });
            }
        })
        .detach();
    }

    fn start_contact_verification(&mut self, user: String, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let Some(session) = self.session.clone() else {
            return;
        };
        let target = user.clone();
        self.manager.contact_check = None;
        self.run(
            w,
            cx,
            move || session.verify_user(user),
            move |v, flow, w, cx| {
                let watcher = flow.clone();
                let watched_user = target.clone();
                let watch = cx.spawn_in(w, async move |this, cx| {
                    while let Some(state) = watcher.next().await {
                        let done = matches!(
                            state,
                            element_native::CheckState::Done
                                | element_native::CheckState::Cancelled
                                | element_native::CheckState::Failed
                        );
                        let is_verified = matches!(state, element_native::CheckState::Done);
                        let keep = this.update_in(cx, |v, w, cx| {
                            if let Some(check) = &mut v.manager.contact_check
                                && Arc::ptr_eq(&check.flow, &watcher)
                            {
                                check.state = state;
                                if is_verified {
                                    v.manager.contact_verified = Some((watched_user.clone(), true));
                                    v.refresh(w, cx);
                                }
                                cx.notify();
                                true
                            } else {
                                false
                            }
                        });
                        if done || !matches!(keep, Ok(true)) {
                            break;
                        }
                    }
                });
                v.manager.contact_check = Some(ContactCheck {
                    user: target,
                    flow,
                    state: element_native::CheckState::Waiting,
                    _watch: watch,
                });
            },
        );
    }

    fn invite_succeeded(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.manager.in_spaces() {
            self.management_back(w, cx);
        } else {
            self.close_drawer(w, cx);
            self.refresh(w, cx);
        }
        let sent = std::time::Instant::now();
        self.manager.invite_sent = Some(sent);
        cx.spawn_in(w, async move |this, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_secs(3))
                .await;
            let _ = this.update_in(cx, |v, _, cx| {
                if v.manager.invite_sent == Some(sent) {
                    v.manager.invite_sent = None;
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    fn space_cooldown(&mut self, action: &Manage, seconds: u64, cx: &mut Context<Self>) {
        self.manager.wait_until = std::time::Instant::now()
            .checked_add(std::time::Duration::from_secs(seconds))
            .map(|t| (action.clone(), t));
        self.manager.workspace.ticker = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(std::time::Duration::from_secs(1))
                    .await;
                if !this
                    .update(cx, |v, cx| {
                        cx.notify();
                        v.manager
                            .wait_until
                            .as_ref()
                            .is_some_and(|(_, t)| *t > std::time::Instant::now())
                    })
                    .unwrap_or(false)
                {
                    break;
                }
            }
        }));
    }

    fn management_failed(
        &mut self,
        action: &Manage,
        error: ChatError,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.manager.in_spaces()
            && matches!(
                error,
                ChatError::Network
                    | ChatError::SpaceRateLimited { .. }
                    | ChatError::SpaceDirectoryDenied
                    | ChatError::MissingRoom
            )
        {
            self.manager.workspace.retry = Some(action.clone());
        }
        if let ChatError::SpaceRateLimited { seconds } = &error {
            self.space_cooldown(action, *seconds, cx);
        }
        if matches!(error, ChatError::SpaceUncertain) {
            if self.manager.pending.take().is_none() {
                self.manager.push();
            }
            self.manager.extra_fields.clear();
            self.manager.pages.push((
                Manage::Info,
                Management {
                    space: None,
                    title: tr::spaces().into(),
                    rows: vec![
                        Choice {
                            label: if matches!(action, Manage::NewChat { .. }) {
                                tr::space_check_chats()
                            } else {
                                tr::space_uncertain()
                            }
                            .into(),
                            action: Manage::Info,
                            confirmation: None,
                            prompt: None,
                            member: None,
                        },
                        Choice {
                            label: tr::refresh().into(),
                            action: spaces::read_after_uncertain(action),
                            confirmation: None,
                            prompt: None,
                            member: None,
                        },
                    ],
                },
            ));
            self.panel = Panel::Manage;
            self.drawer_focus.focus(w, cx);
            cx.notify();
            return;
        }
        if !self.manager.in_spaces()
            && matches!(error, ChatError::Membership | ChatError::MissingRoom)
            && matches!(
                action,
                Manage::Moderate { .. } | Manage::Redact { .. } | Manage::Invite { .. }
            )
        {
            self.close_drawer(w, cx);
            self.refresh(w, cx);
        }
        self.error = Some(error);
    }

    pub(super) fn management_back(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.error = None;
        self.manager.extra_fields.clear();
        if self.manager.pending.take().is_none() {
            self.manager.pages.pop();
            if self.manager.pages.is_empty() {
                self.panel = self.manager.from_settings.take().unwrap_or(Panel::Chats);
                if self.panel == Panel::Chats {
                    self.focus_composer(w, cx);
                }
            }
        }
        self.trim_sheets();
        if let Some((scroll, i)) = self.manager.history.pop() {
            self.manager.scroll = scroll;
            if i == usize::MAX {
                self.manager.restored_row = None;
                self.drawer_focus.focus(w, cx);
            } else {
                let focus = cx.focus_handle();
                focus.focus(w, cx);
                self.manager.restored_row = Some((i, focus));
            }
        } else if self.panel != Panel::Chats {
            self.drawer_focus.focus(w, cx);
            if self.panel == Panel::Manage {
                self.manager.scroll = Default::default();
            }
        }
        if let Some(id) = self
            .manager
            .pages
            .last()
            .and_then(|(_, p)| p.space.as_ref())
            .map(|c| c.id.clone())
        {
            if self.manager.workspace.reload_on_back.remove(&id) {
                self.manage(Manage::SpaceCard { id }, String::new(), w, cx);
            } else {
                self.load_space_cover(id, cx);
            }
        }
        cx.notify();
    }

    pub(super) fn info_depth(&self) -> usize {
        if self.panel == Panel::Manage && self.chat_info_open() {
            self.manager.pages.len()
        } else {
            0
        }
    }

    pub(super) fn can_leave_room_info(&self) -> bool {
        self.panel == Panel::Manage
            && self.chat_info_open()
            && self.manager.contact_check.is_none()
            && self.manager.pending.is_none()
            && !self.group_editing()
            && !self.has_modal_overlay()
            && !self.privacy.locked
            && !self.busy
    }

    pub(super) fn chat_info_open(&self) -> bool {
        let root_is_room = matches!(
            self.manager.pages.first(),
            Some((
                Manage::Room { .. }
                    | Manage::Member { .. }
                    | Manage::Members { .. }
                    | Manage::Message { .. },
                _
            ))
        );
        matches!(
            self.manager.pages.last(),
            Some((
                Manage::Room { .. }
                    | Manage::Member { .. }
                    | Manage::Members { .. }
                    | Manage::Message { .. },
                _
            ))
        ) || (root_is_room
            && matches!(
                self.manager.pages.last(),
                Some((
                    Manage::Integrations { .. }
                        | Manage::Invite { .. }
                        | Manage::Children { .. }
                        | Manage::Candidates { .. },
                    _
                ))
            ))
    }

    pub(super) fn management_title(&self) -> &'static str {
        if matches!(
            self.manager.pending.as_ref().map(|(c, _)| &c.action),
            Some(Manage::Invite { .. })
        ) {
            return tr::add_member();
        }
        if self.manager.in_spaces() {
            return tr::spaces();
        }
        match self.manager.pages.last().map(|(route, _)| route) {
            Some(Manage::Home) => tr::organization(),
            Some(Manage::Room { .. }) => tr::chat_information(),
            Some(Manage::Profile) => tr::my_profile(),
            Some(Manage::BlockedUsers) => tr::blocked_users(),
            Some(Manage::Member { .. }) => tr::member_profile(),
            Some(Manage::Members { .. }) => tr::members_and_roles(),
            _ => tr::manage(),
        }
    }

    fn load_invite_contacts(
        &mut self,
        id: String,
        input: Entity<InputState>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.manager.contacts = None;
        cx.subscribe_in(&input, w, |_, _, event: &InputEvent, _, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        })
        .detach();
        #[cfg(feature = "desktop-tests")]
        if self.preview && self.manager.workspace.stage_two {
            self.manager.contacts = Some(
                [("lev", "Лев Зорин"), ("lisa", "Лиза Волкова")]
                    .into_iter()
                    .map(|(id, name)| element_native::InviteContact {
                        id: format!("@{id}:example.org"),
                        name: name.into(),
                        room: "club".into(),
                        recent: true,
                    })
                    .collect(),
            );
            return;
        }
        let Some(session) = self.session.clone() else {
            return;
        };
        cx.spawn_in(w, async move |this, cx| {
            let result = cx
                .background_spawn(async move { session.invite_contacts(id) })
                .await;
            let _ = this.update_in(cx, |v, _, cx| {
                if v.manager
                    .pending
                    .as_ref()
                    .and_then(|(_, field)| field.as_ref())
                    != Some(&input)
                {
                    return;
                }
                v.manager.contacts = Some(result.unwrap_or_default());
                cx.notify();
            });
        })
        .detach();
    }

    fn invite_panel(&self, id: &str, input: &Entity<InputState>, cx: &Context<Self>) -> Div {
        use gpui_kit::component::Sizable;
        let space = self.show_space_workspace();
        let value = input.read(cx).value();
        let query = value.trim();
        let valid = ruma::UserId::parse(query).is_ok();
        let contacts = self.manager.contacts.as_deref().unwrap_or_default();
        let results: Vec<_> = contacts
            .iter()
            .filter(|c| c.matches(query))
            .take(12)
            .collect();
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div().font_weight(FontWeight::SEMIBOLD).child(
                    self.rooms
                        .iter()
                        .find(|r| r.id == id)
                        .map_or_else(|| id.to_owned(), |r| r.title.clone()),
                ),
            )
            .when(valid, |d| {
                d.child(
                    div()
                        .text_sm()
                        .text_color(tone(0x536980))
                        .child(query.to_owned()),
                )
            })
            .child(if space {
                div().rounded(px(12.)).bg(tone(0xffffff)).p_1().child(
                    Input::new(input)
                        .large()
                        .appearance(false)
                        .bordered(false)
                        .disabled(self.busy)
                        .aria_label(tr::find_a_member()),
                )
            } else {
                div().child(
                    Input::new(input)
                        .disabled(self.busy)
                        .aria_label(tr::find_a_member()),
                )
            })
            .when(!space || !query.is_empty(), |d| {
                d.child(
                    div()
                        .flex()
                        .justify_end()
                        .gap_2()
                        .child(
                            Button::new("invite-cancel")
                                .label(tr::cancel())
                                .disabled(self.busy)
                                .on_click(cx.listener(|v, _, w, cx| v.management_back(w, cx))),
                        )
                        .child(
                            Button::new("invite-send")
                                .primary()
                                .label(tr::invite())
                                .disabled(self.busy || !valid)
                                .on_click(cx.listener(|v, _, w, cx| v.apply_choice(w, cx))),
                        ),
                )
            })
            .child(drawer::heading(if self.manager.contacts.is_none() {
                tr::loading()
            } else if results.is_empty() {
                tr::enter_a_full_matrix_id()
            } else if space {
                tr::spaces_contacts()
            } else if query.is_empty() {
                tr::recent_contacts()
            } else {
                tr::known_contacts()
            }))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .when(space, |d| d.bg(tone(0xffffff)).rounded(px(14.)).py_1())
                    .when(!space, |d| d.gap_2())
                    .children(results.into_iter().map(|c| {
                        let id = c.id.clone();
                        let field = input.clone();
                        div()
                            .id(format!("invite-{}", c.id))
                            .test_support()
                            .role(Role::Button)
                            .aria_label(format!("{} {}", c.name, c.id))
                            .tab_index(0)
                            .cursor_pointer()
                            .flex()
                            .items_center()
                            .gap_3()
                            .px_3()
                            .py_2()
                            .rounded_lg()
                            .hover(|d| d.bg(tone(0xeff4f9)))
                            .focus_visible(|d| d.bg(tone(0xe6f2ff)))
                            .when(c.id == query, |d| d.bg(tone(0xe6f2ff)))
                            .child(self.space_person(&c.room, &c.id, &c.name, 36., cx))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .child(
                                        div()
                                            .truncate()
                                            .font_weight(FontWeight::MEDIUM)
                                            .child(c.name.clone()),
                                    )
                                    .child(
                                        div()
                                            .truncate()
                                            .text_sm()
                                            .text_color(tone(0x718196))
                                            .child(id.clone()),
                                    ),
                            )
                            .when(space, |d| {
                                d.child(div().text_color(tone(0x62758c)).child(if c.id == query {
                                    "✓"
                                } else {
                                    "+"
                                }))
                            })
                            .on_click(cx.listener(move |v, _, w, cx| {
                                if !v.busy {
                                    field.update(cx, |f, cx| {
                                        f.set_value(id.clone(), w, cx);
                                        f.focus(w, cx);
                                    });
                                    cx.notify();
                                }
                            }))
                    })),
            )
    }

    fn choose_management(
        &mut self,
        i: usize,
        mut item: Choice,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use Manage::*;
        if self.busy {
            return;
        }

        if self.privacy.locked {
            return;
        }
        self.manager.selected_row = Some(i);
        if self.prepare_space_action(&mut item, w, cx) {
            return;
        }
        self.manager.workspace.name_required = false;
        self.manager.space_choice(&mut item, w, cx);
        if matches!(item.action, Direct { .. })
            || (item.prompt.is_none() && item.confirmation.is_none())
        {
            self.manage(item.action.clone(), String::new(), w, cx);
        } else {
            let field = item.prompt.clone().map(|hint| {
                let input = cx.new(|cx| {
                    InputState::new(w, cx).placeholder(
                        if matches!(item.action, Manage::Invite { .. }) {
                            tr::name_or_user_server().to_string()
                        } else {
                            hint
                        },
                    )
                });
                input.update(cx, |field, cx| {
                    if let Some((_, page)) = self.manager.pages.last() {
                        match &item.action {
                            Manage::EditSpace { name, .. } => field.set_value(name.clone(), w, cx),
                            Manage::SpaceTopic { .. } => {
                                if let Some(card) = &page.space {
                                    field.set_value(card.topic.clone(), w, cx);
                                }
                            }
                            Manage::Rename { .. } if page.space.is_some() => {
                                field.set_value(page.title.clone(), w, cx)
                            }
                            Manage::SearchSpaces { query, .. } => {
                                field.set_value(query.clone(), w, cx)
                            }
                            _ => {}
                        }
                    }
                    if item.action == Manage::RenameProfile
                        && let Some((_, page)) = self.manager.pages.last()
                        && let Some(name) = page.rows.get(1)
                        && name.label != tr::no_name_set()
                    {
                        field.set_value(name.label.clone(), w, cx);
                    }
                    field.focus(w, cx);
                });
                if item.confirmation.is_none() {
                    cx.subscribe_in(&input, w, |view, src, event: &InputEvent, w, cx| {
                        if matches!(
                            event,
                            InputEvent::PressEnter {
                                shift: false,
                                secondary: false
                            }
                        ) && view.manager.pending.as_ref().is_some_and(|(choice, i)| {
                            choice.confirmation.is_none() && i.as_ref() == Some(src)
                        }) {
                            view.apply_choice(w, cx);
                        }
                    })
                    .detach();
                }
                input
            });
            if let (Manage::Invite { id }, Some(input)) = (&item.action, &field) {
                self.load_invite_contacts(id.clone(), input.clone(), w, cx);
            }
            self.manager.push();
            self.manager.pending = Some((item.clone(), field));
            cx.notify();
        }
    }

    fn apply_choice(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some((item, input)) = &self.manager.pending {
            let text = input
                .as_ref()
                .map(|i| i.read(cx).value().to_string())
                .unwrap_or_default();
            if input.is_some()
                && text.trim().is_empty()
                && !matches!(
                    item.action,
                    Manage::SearchSpaces { .. } | Manage::SpaceTopic { .. }
                )
            {
                if matches!(
                    item.action,
                    Manage::NewSpace { .. } | Manage::NewChat { .. }
                ) && let Some(input) = input
                {
                    self.manager.workspace.name_required = true;
                    self.manager.scroll.set_offset(Default::default());
                    input.update(cx, |field, cx| field.focus(w, cx));
                    cx.notify();
                }
                return;
            }
            let text = if matches!(item.action, Manage::Invite { .. }) {
                text.trim().to_owned()
            } else {
                text
            };
            self.manage(
                self.manager.space_input(item.action.clone(), &text, cx),
                text,
                w,
                cx,
            );
        }
    }

    pub(super) fn profile_sheet(&self, cx: &Context<Self>) -> Div {
        div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .occlude()
            .bg(appearance::scrim())
            .p_4()
            .tab_group()
            .child(
                div()
                    .id("profile-sheet")
                    .test_support()
                    .w(px(412.))
                    .max_w_full()
                    .max_h_full()
                    .overflow_y_scroll()
                    .bg(tone(0xffffff))
                    .border_1()
                    .border_color(appearance::surface_border())
                    .rounded(px(14.))
                    .shadow_lg()
                    .p_4()
                    .children(self.error_banner())
                    .child(self.management_panel(cx))
                    .when(self.manager.pending.is_none(), |d| {
                        d.child(
                            div().flex().justify_end().pt_2().child(
                                Button::new("profile-done")
                                    .disabled(self.busy)
                                    .label(tr::done())
                                    .on_click(cx.listener(|v, _, w, cx| v.management_back(w, cx))),
                            ),
                        )
                    }),
            )
    }

    pub(super) fn management_panel(&self, cx: &Context<Self>) -> impl IntoElement {
        use Manage::*;
        if let Some((
            Choice {
                action: Invite { id },
                ..
            },
            Some(input),
        )) = &self.manager.pending
        {
            return self.invite_panel(id, input, cx);
        }
        let (route, page) = self.manager.pages.last().unwrap();
        let room = match route {
            Room { id } if page.space.is_none() => self.rooms.iter().find(|room| room.id == *id),
            _ => None,
        };
        let active = room.filter(|c| self.current.as_ref().is_some_and(|r| r.id == c.id));
        let info = |i: usize| {
            page.rows
                .get(i)
                .filter(|r| r.action == Info)
                .map(|r| r.label.clone())
        };
        let mut title = page.title.clone();
        let mut subtitle = None;
        let mut skip = 0;
        let portrait =
            match route {
                Profile => {
                    subtitle = info(0);
                    if let Some(name) = info(1) {
                        title = name;
                    }
                    skip = 2;
                    Some(self.profile_photo(
                        title.chars().take(1).collect::<String>().to_uppercase(),
                        cx,
                    ))
                }
                Message { id, user, .. } => {
                    subtitle = Some(user.clone());
                    Some(self.member_photo(id, user, &self.sender_name(user), 42., cx))
                }
                Member { id, user } => {
                    subtitle = Some(user.clone());
                    skip = 1;
                    Some(self.member_photo(id, user, &title, 84., cx))
                }
                Room { id } if page.space.is_none() => {
                    subtitle = Some(id.clone());
                    skip = 1;
                    room.map(|c| {
                        title = c.title.clone();
                        self.avatar(c, 84., cx)
                    })
                }
                _ => None,
            };
        let card =
            div()
                .flex()
                .flex_col()
                .gap_2()
                .when(!matches!(route, Members { .. } | Home), |d| {
                    d.child(
                        div()
                            .flex()
                            .flex_col()
                            .items_center()
                            .gap_2()
                            .py_3()
                            .children(portrait)
                            .child(
                                div()
                                    .max_w_full()
                                    .truncate()
                                    .text_lg()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(title),
                            )
                            .when_some(subtitle, |d, text| {
                                let copied = self.is_copied(&text);
                                let link_copied = drawer::matrix_to_url(&text)
                                    .is_some_and(|u| self.is_copied(&u));
                                d.child(
                                    div()
                                        .max_w_full()
                                        .text_sm()
                                        .text_color(tone(0x718196))
                                        .child(drawer::matrix_id(text, copied, link_copied, cx)),
                                )
                            })
                            .when_some(room, |d, c| {
                                d.child(div().text_sm().text_color(tone(0x567085)).child(
                                    if c.encrypted {
                                        tr::end_to_end_encrypted_in_matrix()
                                    } else {
                                        tr::not_encrypted()
                                    },
                                ))
                                .children(
                                    c.topic
                                        .clone()
                                        .filter(|s| !s.is_empty())
                                        .map(|s| div().text_sm().text_center().child(s)),
                                )
                            })
                            .when_some(
                                match route {
                                    Member { user, .. } => Some(user.clone()),
                                    _ => None,
                                },
                                |d, member_id| {
                                    let active_check = self
                                        .manager
                                        .contact_check
                                        .as_ref()
                                        .filter(|c| c.user == member_id);
                                    let verified = self
                                        .manager
                                        .contact_verified
                                        .as_ref()
                                        .filter(|(u, _)| u == &member_id)
                                        .map(|(_, ok)| *ok);
                                    d.when_some(active_check, |d, check| {
                                        use element_native::{CheckAnswer, CheckState};
                                        let yes = check.flow.clone();
                                        let no = check.flow.clone();
                                        let cancel = check.flow.clone();
                                        let retry_user = member_id.clone();
                                        let box_el = div()
                                            .w_full()
                                            .mt_2()
                                            .p_3()
                                            .rounded(px(12.))
                                            .border_1()
                                            .border_color(appearance::surface_border())
                                            .bg(tone(0xeff4f9))
                                            .flex()
                                            .flex_col()
                                            .gap_2();
                                        d.child(match &check.state {
                                            CheckState::Waiting => box_el
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .text_color(tone(0x536980))
                                                        .child(tr::waiting_for_the_other_device()),
                                                )
                                                .child(
                                                    Button::new("cancel-contact-verify")
                                                        .compact()
                                                        .label(tr::cancel())
                                                        .on_click(cx.listener(move |v, _, _, cx| {
                                                            cancel.answer(CheckAnswer::Cancel);
                                                            v.manager.contact_check = None;
                                                            cx.notify();
                                                        })),
                                                ),
                                            CheckState::Compare {
                                                symbols,
                                                descriptions,
                                            } => box_el
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .text_color(tone(0x536980))
                                                        .child(tr::compare_all_seven_emoji_in_order_on()),
                                                )
                                                .child(
                                                    div()
                                                        .flex()
                                                        .flex_wrap()
                                                        .justify_center()
                                                        .gap_2()
                                                        .children(symbols.iter().enumerate().map(|(i, glyph)| {
                                                            let desc = descriptions.get(i).cloned().unwrap_or_default();
                                                            div()
                                                                .flex()
                                                                .flex_col()
                                                                .items_center()
                                                                .min_w(px(56.))
                                                                .child(div().text_xl().child(glyph.clone()))
                                                                .when(!desc.is_empty(), |d| {
                                                                    d.child(
                                                                        div()
                                                                            .text_xs()
                                                                            .text_center()
                                                                            .text_color(tone(0x536980))
                                                                            .child(desc),
                                                                    )
                                                                })
                                                        })),
                                                )
                                                .child(
                                                    div()
                                                        .flex()
                                                        .justify_end()
                                                        .gap_2()
                                                        .child(
                                                            Button::new("contact-mismatch")
                                                                .compact()
                                                                .danger()
                                                                .label(tr::they_do_not_match())
                                                                .on_click(move |_, _, _| {
                                                                    no.answer(CheckAnswer::Mismatch);
                                                                }),
                                                        )
                                                        .child(
                                                            Button::new("contact-match")
                                                                .compact()
                                                                .primary()
                                                                .label(tr::they_match())
                                                                .on_click(move |_, _, _| {
                                                                    yes.answer(CheckAnswer::Match);
                                                                }),
                                                        ),
                                                ),
                                            CheckState::Confirmed => box_el.child(
                                                div()
                                                    .text_xs()
                                                    .text_color(tone(0x536980))
                                                    .child(tr::waiting_for_the_other_device()),
                                            ),
                                            CheckState::Done => box_el.child(
                                                div()
                                                    .text_sm()
                                                    .font_weight(FontWeight::MEDIUM)
                                                    .text_color(tone(0x1d8a4e))
                                                    .child(format!("✓ {}", tr::contact_verified())),
                                            ),
                                            CheckState::Cancelled | CheckState::Failed => box_el
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .text_color(tone(0xc43749))
                                                        .child(tr::verification_canceled()),
                                                )
                                                .child(
                                                    Button::new("retry-contact-verify")
                                                        .compact()
                                                        .label(tr::verify_contact())
                                                        .on_click(cx.listener(move |v, _, w, cx| {
                                                            v.start_contact_verification(
                                                                retry_user.clone(),
                                                                w,
                                                                cx,
                                                            );
                                                        })),
                                                ),
                                            _ => box_el,
                                        })
                                    })
                                    .when(active_check.is_none(), |d| {
                                        let verify_user = member_id.clone();
                                        d.when_some(verified, |d, ok| {
                                            if ok {
                                                d.child(
                                                    div()
                                                        .text_xs()
                                                        .font_weight(FontWeight::MEDIUM)
                                                        .text_color(tone(0x1d8a4e))
                                                        .child(format!("✓ {}", tr::contact_verified())),
                                                )
                                            } else {
                                                d.child(
                                                    div()
                                                        .flex()
                                                        .items_center()
                                                        .gap_2()
                                                        .pt_1()
                                                        .child(
                                                            div()
                                                                .text_xs()
                                                                .text_color(tone(0x718196))
                                                                .child(tr::contact_not_verified()),
                                                        )
                                                        .child(
                                                            Button::new("verify-contact")
                                                                .compact()
                                                                .label(tr::verify_contact())
                                                                .disabled(self.busy)
                                                                .on_click(cx.listener(
                                                                    move |v, _, w, cx| {
                                                                        v.start_contact_verification(
                                                                            verify_user.clone(),
                                                                            w,
                                                                            cx,
                                                                        );
                                                                    },
                                                                )),
                                                        ),
                                                )
                                            }
                                        })
                                    })
                                },
                            ),
                    )
                });
        if let Some((item, input)) = &self.manager.pending {
            let destructive = matches!(
                item.action,
                Leave { .. }
                    | Moderate {
                        operation: element_native::Moderation::Kick
                            | element_native::Moderation::Ban,
                        ..
                    }
                    | Block { blocked: true, .. }
                    | Redact { .. }
                    | Report { .. }
                    | ReportUser { .. }
                    | ReportMessage { .. }
                    | RemoveAvatar
                    | RemoveWidget { .. }
                    | Link { add: false, .. }
            );
            return card
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(item.label.clone()),
                )
                .children(
                    item.confirmation
                        .clone()
                        .map(|text| div().text_sm().text_color(tone(0x536980)).child(text)),
                )
                .when_some(input.as_ref(), |d, input| {
                    d.child(
                        Input::new(input)
                            .disabled(self.busy)
                            .aria_label(item.prompt.clone().unwrap_or_default()),
                    )
                })
                .child(self.space_fields(&item.action, cx))
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .gap_2()
                        .pt_1()
                        .child(
                            Button::new("profile-cancel")
                                .disabled(self.busy)
                                .label(tr::cancel())
                                .on_click(cx.listener(|v, _, w, cx| v.management_back(w, cx))),
                        )
                        .child(
                            Button::new("apply")
                                .disabled(self.busy)
                                .when(destructive, |b| b.danger())
                                .when(!destructive, |b| b.primary())
                                .label(match item.action {
                                    NewSpace { .. } | NewChat { .. } => tr::create(),
                                    SearchSpaces { .. } => tr::space_find(),
                                    RenameProfile | SpaceTopic { .. } => tr::save(),
                                    Avatar => tr::choose_photo_dialog(),
                                    RemoveAvatar => tr::remove_photo(),
                                    _ => tr::confirm(),
                                })
                                .on_click(cx.listener(|v, _, w, cx| v.apply_choice(w, cx))),
                        ),
                );
        }
        let card = card.when(self.manager.invite_sent.is_some(), |d| {
            d.child(
                div()
                    .text_sm()
                    .text_color(tone(0x1d8a4e))
                    .child(tr::invitation_sent()),
            )
        });
        let card = card.when_some(page.space.as_ref(), |d, space| {
            d.child(self.space_summary(space, cx))
        });
        let mut rows: Vec<_> = page.rows.iter().enumerate().skip(skip).collect();
        if page
            .space
            .as_ref()
            .is_some_and(|card| card.is_space && card.membership == "join")
        {
            rows.sort_by_key(|(_, row)| spaces::section(&row.action).0);
        }
        if room.is_some_and(|c| !c.direct && !c.space && !c.invited) {
            rows.retain(|(_, row)| !matches!(row.action, Rename { .. }));
        }
        if room.is_some() {
            rows.sort_by_key(|(_, r)| !matches!(r.action, Members { .. }));
        } else if matches!(route, Members { .. }) {
            rows.sort_by_key(|(_, r)| match &r.action {
                Members { .. } if r.prompt.is_some() => 0u8,
                Invite { .. } => 1,
                _ => 2,
            });
        }
        let pill = |id: &'static str, icon: &'static [u8], label: &'static str| {
            div()
                .id(id)
                .test_support()
                .role(Role::Button)
                .aria_label(label)
                .tab_index(0)
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap_1()
                .py_2()
                .px_1()
                .rounded(px(10.))
                .bg(tone(0xeff4f9))
                .border_1()
                .border_color(appearance::surface_border())
                .cursor_pointer()
                .hover(|d| d.bg(tone(0xe6f2ff)))
                .focus_visible(|d| d.border_color(tone(0x2484e8)))
                .child(svg().data(icon).size(px(16.)).text_color(tone(0x146fc8)))
                .child(
                    div()
                        .max_w_full()
                        .text_center()
                        .text_size(rems(11. / 13.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(tone(0x146fc8))
                        .child(label),
                )
        };
        let card =
            card.when_some(room.filter(|c| !c.invited), |d, chat| {
                use element_native::Alerts;
                let muted = chat.alerts == Alerts::Silent;
                let value = match chat.alerts {
                    Alerts::Default => tr::default(),
                    Alerts::All => tr::all_messages(),
                    Alerts::Mentions => tr::mentions_and_keywords(),
                    Alerts::Silent => tr::off(),
                };
                let action = if muted {
                    tr::unmute()
                } else {
                    tr::mute_chat_action()
                };
                let mute_id = chat.id.clone();
                let settings_id = chat.id.clone();
                let edit_chat = chat.clone();
                let can_edit = self.can_edit_group(chat);
                let show_media = active.is_some() && self.timeline.is_some();
                d.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(6.))
                        .px_2()
                        .pb_2()
                        .child(
                            div()
                                .id("info-mute")
                                .test_support()
                                .role(Role::Button)
                                .tab_index(0)
                                .aria_label(format!(
                                    "{} · {} · {}",
                                    tr::notifications_title(),
                                    value,
                                    action
                                ))
                                .flex()
                                .items_center()
                                .flex_wrap()
                                .gap_2()
                                .rounded(px(10.))
                                .border_1()
                                .border_color(appearance::surface_border())
                                .bg(tone(0xeff4f9))
                                .px_3()
                                .py_2()
                                .cursor_pointer()
                                .hover(|d| d.bg(tone(0xe6f2ff)))
                                .focus_visible(|d| d.border_color(tone(0x2484e8)))
                                .child(svg().size(px(16.)).text_color(tone(0x146fc8)).data(
                                    if muted {
                                        include_bytes!("icons/bell-off.svg").as_slice()
                                    } else {
                                        include_bytes!("icons/bell.svg").as_slice()
                                    },
                                ))
                                .child(tr::notifications_title())
                                .child(div().flex_1().min_w_0())
                                .child(div().text_sm().text_color(tone(0x146fc8)).child(value))
                                .on_click(cx.listener(move |v, _, w, cx| {
                                    if v.busy {
                                        return;
                                    }
                                    let next = if muted {
                                        element_native::Alerts::Default
                                    } else {
                                        element_native::Alerts::Silent
                                    };
                                    if let Some(s) = v.session.clone() {
                                        let id = mute_id.clone();
                                        v.run(
                                            w,
                                            cx,
                                            move || s.set_alerts(id, next),
                                            |v, _, w, cx| v.refresh(w, cx),
                                        );
                                    }
                                })),
                        )
                        .child(
                            div()
                                .flex()
                                .gap(px(6.))
                                .when(can_edit, |d| {
                                    d.child(
                                        pill(
                                            "info-edit",
                                            include_bytes!("icons/pencil.svg"),
                                            tr::edit(),
                                        )
                                        .on_click(
                                            cx.listener(move |v, _, w, cx| {
                                                v.edit_group(edit_chat.clone(), w, cx);
                                            }),
                                        ),
                                    )
                                })
                                .when(show_media, |d| {
                                    d.child(
                                        pill(
                                            "room-media",
                                            include_bytes!("icons/layers.svg"),
                                            tr::media_and_files(),
                                        )
                                        .on_click(
                                            cx.listener(|v, _, w, cx| {
                                                if !v.busy {
                                                    v.show_media(w, cx);
                                                }
                                            }),
                                        ),
                                    )
                                })
                                .child(
                                    pill(
                                        "room-options",
                                        include_bytes!("icons/settings.svg"),
                                        tr::settings_title(),
                                    )
                                    .on_click(cx.listener(
                                        move |v, _, w, cx| {
                                            v.open_room_settings(settings_id.clone(), w, cx)
                                        },
                                    )),
                                ),
                        ),
                )
            });
        let mut last_section = None;
        card.child(div().children(rows.into_iter().map(|(i, row)| {
            if active.is_some() && matches!(row.action, Open { .. }) {
                return div().into_any_element();
            }
            let line = div().py_2().px_2().child(row.label.clone());
            if row.action == Manage::Info {
                return line.text_color(tone(0x567085)).into_any_element();
            }
            let item = row.clone();

            let icon: &[u8] = match &row.action {
                Archive { .. } | Folder { .. } => include_bytes!("icons/archive.svg"),
                Members { .. } if row.prompt.is_some() => include_bytes!("icons/search.svg"),
                Members { .. } | Moderate { .. } => include_bytes!("icons/users.svg"),
                Profile | Avatar => include_bytes!("icons/user.svg"),
                RemoveAvatar => include_bytes!("icons/trash-2.svg"),
                Invite { .. } => include_bytes!("icons/user-plus.svg"),
                Rename { .. } | RenameProfile => include_bytes!("icons/pencil.svg"),
                Leave { .. } => include_bytes!("icons/log-out.svg"),
                BlockedUsers | Block { .. } => include_bytes!("icons/lock-keyhole.svg"),
                Report { .. } | ReportMessage { .. } | ReportUser { .. } => {
                    include_bytes!("icons/flag.svg")
                }
                SearchSpaces { .. } => include_bytes!("icons/search.svg"),
                PublishSpace { .. } | Directory { .. } => include_bytes!("icons/globe.svg"),
                NewSpace { .. }
                | SpaceCard { .. }
                | SpaceItem { is_space: true, .. }
                | Subspaces { .. } => include_bytes!("icons/layers.svg"),
                NewChat { .. } | SpaceItem { .. } => include_bytes!("icons/message-circle.svg"),
                PreviewSpace { .. } | Link { .. } | RetryLink { .. } => {
                    include_bytes!("icons/link.svg")
                }
                Integrations { .. } | External { .. } => include_bytes!("icons/link.svg"),
                Tag { .. } | Spaces | Children { .. } => include_bytes!("icons/layers.svg"),
                Direct { .. } | Open { .. } | Room { .. } => {
                    include_bytes!("icons/message-circle.svg")
                }
                _ => include_bytes!("icons/settings.svg"),
            };
            let button = if let Room { id } = &row.action
                && let Some(chat) = self.rooms.iter().find(|r| &r.id == id)
            {
                div()
                    .id(("manage", i))
                    .tab_index(0)
                    .role(Role::Button)
                    .aria_label(chat.title.clone())
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .gap_3()
                    .px_3()
                    .py_2()
                    .rounded_lg()
                    .hover(|d| d.bg(tone(0xeff4f9)))
                    .focus_visible(|d| d.bg(tone(0xe6f2ff)))
                    .child(self.avatar(chat, 38., cx))
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .truncate()
                            .child(chat.title.clone()),
                    )
                    .child(
                        svg()
                            .data(include_bytes!("icons/chevron-right.svg"))
                            .size(px(16.))
                            .text_color(tone(0x718196)),
                    )
            } else if matches!(route, Message { .. }) && matches!(row.action, Member { .. }) {
                drawer::row(
                    ("manage", i),
                    include_bytes!("icons/user.svg"),
                    tr::sender_profile(),
                    false,
                )
            } else if let Member { id, user } = &row.action {
                let (name, status) = row
                    .label
                    .rsplit_once(&format!(" · {user} · "))
                    .unwrap_or((&row.label, ""));
                div()
                    .id(("manage", i))
                    .role(Role::Button)
                    .aria_label(row.label.clone())
                    .tab_index(0)
                    .flex()
                    .items_center()
                    .gap_3()
                    .px_3()
                    .py_2()
                    .rounded_lg()
                    .cursor_pointer()
                    .hover(|d| d.bg(tone(0xeff4f9)))
                    .focus_visible(|d| d.bg(tone(0xe6f2ff)))
                    .child(self.member_photo(id, user, name, 42., cx))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_1()
                                    .child(
                                        div()
                                            .truncate()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .child(name.to_owned()),
                                    )
                                    .when(
                                        self.current.as_ref().is_some_and(|chat| &chat.id == id),
                                        |d| {
                                            d.children(
                                                self.unsigned_badge(user, ("member-warning", i)),
                                            )
                                        },
                                    ),
                            )
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(tone(0x718196))
                                    .truncate()
                                    .child(user.clone()),
                            )
                            .when(!status.is_empty(), |d| {
                                d.child(
                                    div()
                                        .text_xs()
                                        .text_color(tone(0x2479b3))
                                        .truncate()
                                        .child(status.to_owned()),
                                )
                            }),
                    )
            } else {
                drawer::row(
                    ("manage", i),
                    icon,
                    row.label.clone(),
                    matches!(
                        row.action,
                        Leave { .. }
                            | Report { .. }
                            | ReportMessage { .. }
                            | ReportUser { .. }
                            | Block { blocked: true, .. }
                            | Redact { .. }
                            | RemoveAvatar
                            | RemoveWidget { .. }
                            | Moderate {
                                operation: element_native::Moderation::Ban
                                    | element_native::Moderation::Kick,
                                ..
                            }
                    ),
                )
            };
            let button = button
                .when_some(
                    self.manager
                        .restored_row
                        .as_ref()
                        .filter(|(index, _)| *index == i),
                    |d, (_, focus)| d.track_focus(focus),
                )
                .test_support()
                .on_click(cx.listener(move |v, _, w, cx| {
                    v.choose_management(i, item.clone(), w, cx);
                }));
            if page
                .space
                .as_ref()
                .is_some_and(|c| c.is_space && c.membership == "join")
            {
                let (key, heading) = spaces::section(&row.action);
                if last_section.replace(key) != Some(key) {
                    return div()
                        .child(drawer::heading(heading))
                        .child(button)
                        .into_any_element();
                }
            }
            button.into_any_element()
        })))
    }
}

#[cfg(all(test, feature = "desktop-tests"))]
mod tests {
    use super::{Choice, Draft, Manage, Management, Messenger, Panel};
    #[test]
    fn search_menu_can_target_another_chat_while_room_info_is_open() {
        use gpui_kit::{TestAppContext, px, size, test::TestWindowExt};
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let (view, cx) = app.add_window_view(|w, cx| {
            let mut v = Messenger::new(w, cx);
            v.restored = true;
            v.preview = true;
            let mut a = crate::view::tests::room();
            a.encrypted = false;
            let mut b = a.clone();
            b.id = "!two:example.org".into();
            b.title = "Room Two".into();
            v.replace_rooms(vec![a, b]);
            v.focus_search(w, cx);
            v
        });
        cx.simulate_resize(size(px(1400.), px(800.)));
        cx.update(|w, cx| {
            w.render_frame(cx);
            w.input("room", cx);
        });
        cx.update(|w, cx| {
            w.render_frame(cx);
            w.right_click(("search-row", 0usize), cx);
            let first = view.update(cx, |v, cx| {
                let (id, _) = v.room_menu.take().unwrap();
                v.panel = Panel::Manage;
                v.manager.pages.push((
                    Manage::Room { id: id.clone() },
                    Management {
                        space: None,
                        title: "Room".into(),
                        rows: vec![],
                    },
                ));
                v.drawer_focus.focus(w, cx);
                cx.notify();
                id
            });
            w.render_frame(cx);
            assert!(w.try_find("info-panel").is_some());
            w.right_click(("search-row", 1usize), cx);
            w.render_frame(cx);
            let v = view.read(cx);
            assert!(v.room_menu.as_ref().is_some_and(|(id, _)| id != &first));
            assert!(v.panel == Panel::Chats && v.manager.pages.is_empty());
            assert_eq!(v.search.read(cx).value().as_ref(), "room");
            assert!(w.try_find("room-actions").is_some());
        });
    }

    #[test]
    fn unsigned_members_restore_the_selected_row_after_back() {
        use gpui_kit::{TestAppContext, point, px, test::TestWindowExt};
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let (view, cx) = app.add_window_view(|w, cx| {
            let mut v = Messenger::new(w, cx);
            v.preview = true;
            let mut chat = crate::view::tests::room();
            chat.encrypted = true;
            v.current = Some(chat);
            v.people.trust.unsigned_users = (0..100)
                .map(|i| format!("@person{i:02}:example.org"))
                .collect();
            v.unsigned_members(w, cx);
            v
        });
        cx.update(|w, cx| {
            w.render_frame(cx);
            let scroll = view.read(cx).manager.scroll.clone();
            scroll.set_offset(point(px(0.), px(-1200.)));
            w.render_frame(cx);
            let before = scroll.offset();
            assert!(before.y < px(0.));
            view.update(cx, |v, cx| {
                let page = &v.manager.pages[0].1;
                assert_eq!(page.rows.len(), 100);
                let action = page.rows[16].action.clone();
                assert!(matches!(action, Manage::Member { .. }));
                v.manager.selected_row = Some(16);
                v.manager.push();
                v.manager.pages.push((
                    action,
                    Management {
                        space: None,
                        title: "Person".into(),
                        rows: vec![],
                    },
                ));
                cx.notify();
            });
            w.render_frame(cx);
            w.press("escape", cx);
            w.render_frame(cx);
            let manager = &view.read(cx).manager;
            assert_eq!(manager.scroll.offset(), before);
            assert!(manager.restored_row.as_ref().unwrap().1.is_focused(w));
        });
    }

    #[test]
    fn invite_search_selects_without_sending() {
        use gpui_kit::{TestAppContext, test::TestWindowExt};
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let (view, cx) = app.add_window_view(|w, cx| {
            let mut v = Messenger::new(w, cx);
            v.preview = true;
            v.panel = Panel::Manage;
            let room = crate::view::tests::room();
            let id = room.id.clone();
            v.rooms.push(room);
            v.manager.pages.push((
                Manage::Members { id: id.clone() },
                Management {
                    space: None,
                    title: "Test".into(),
                    rows: vec![Choice {
                        member: None,
                        action: Manage::Invite { id },
                        label: "Invite".into(),
                        prompt: Some("ID".into()),
                        confirmation: Some("Confirm".into()),
                    }],
                },
            ));
            v
        });
        cx.update(|w, cx| {
            w.render_frame(cx);
            w.click(("manage", 0usize), cx);
            view.update(cx, |v, cx| {
                v.manager.contacts = Some(vec![element_native::InviteContact {
                    id: "@anna:example.org".into(),
                    name: "Анна".into(),
                    room: "!other:example.org".into(),
                    recent: false,
                }]);
                cx.notify();
            });
            w.render_frame(cx);
            assert!(w.try_find("invite-@anna:example.org").is_none());
            let input = view
                .read(cx)
                .manager
                .pending
                .as_ref()
                .unwrap()
                .1
                .clone()
                .unwrap();
            input.update(cx, |f, cx| f.set_value("АНН", w, cx));
            view.update(cx, |_, cx| cx.notify());
            w.render_frame(cx);
            w.click("invite-@anna:example.org", cx);
            assert_eq!(input.read(cx).value().as_ref(), "@anna:example.org");
            assert!(!view.read(cx).busy);
            assert!(view.read(cx).manager.pending.is_some());
            view.update(cx, |v, cx| v.invite_succeeded(w, cx));
            w.render_frame(cx);
            assert!(view.read(cx).panel == Panel::Chats);
            assert!(view.read(cx).manager.pages.is_empty());
            assert!(w.try_find("invite-sent").is_some());
        });
    }

    #[test]
    fn group_editor_requires_permission_and_keeps_draft_separate() {
        use gpui_kit::{TestAppContext, test::TestWindowExt};
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let (view, cx) = app.add_window_view(|w, cx| {
            let mut v = Messenger::new(w, cx);
            v.panel = Panel::Manage;
            let mut room = crate::view::tests::room();
            room.topic = Some("First line\nSecond".into());
            v.manager.pages.push((
                Manage::Room {
                    id: room.id.clone(),
                },
                Management {
                    space: None,
                    title: room.title.clone(),
                    rows: vec![],
                },
            ));
            v.rooms.push(room);
            v.draft
                .update(cx, |field, cx| field.set_value("draft", w, cx));
            v
        });
        cx.update(|w, cx| {
            view.update(cx, |v, cx| {
                v.edit_group(v.rooms[0].clone(), w, cx);
                assert!(!v.group_editing());
                v.manager.rights.topic = true;
                cx.notify();
            });
            w.render_frame(cx);
            assert!(w.try_find("edit-group").is_none());
            assert!(w.try_find("room-options").is_some());
            view.update(cx, |v, cx| v.edit_group(v.rooms[0].clone(), w, cx));
            w.render_frame(cx);
            assert!(w.try_find("group-editor").is_some());
            let editor = view.read(cx).manager.editor.as_ref().unwrap();
            let input = editor.topic.clone().unwrap();
            assert_eq!(input.read(cx).value().as_ref(), "First line\nSecond");
            input.update(cx, |field, cx| field.set_value("", w, cx));
            w.press("escape", cx);
            let v = view.read(cx);
            assert!(!v.group_editing() && v.panel == Panel::Manage);
            assert_eq!(v.draft.read(cx).value().as_ref(), "draft");
            assert_eq!(v.rooms[0].topic.as_deref(), Some("First line\nSecond"));
            view.update(cx, |v, cx| {
                v.manager.rights.topic = false;
                v.manager.rights.avatar = true;
                v.rooms[0].direct = true;
                cx.notify();
            });
            view.update(cx, |v, cx| {
                v.edit_group(v.rooms[0].clone(), w, cx);
                assert!(!v.group_editing());
                v.rooms[0].direct = false;
                cx.notify();
            });
            w.render_frame(cx);
            view.update(cx, |v, cx| v.edit_group(v.rooms[0].clone(), w, cx));
            w.render_frame(cx);
            assert!(
                view.read(cx)
                    .manager
                    .editor
                    .as_ref()
                    .unwrap()
                    .topic
                    .is_none()
            );
            w.press("escape", cx);
            assert!(!view.read(cx).group_editing());
        });
    }

    #[test]
    fn sidebar_edits_only_the_target_group_and_preserves_current_chat() {
        use gpui_kit::{TestAppContext, test::TestWindowExt};
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let (view, cx) = app.add_window_view(|w, cx| {
            let mut v = Messenger::new(w, cx);
            v.preview = true;
            let target = crate::view::tests::room();
            let mut current = target.clone();
            current.id = "!two:example.org".into();
            v.current = Some(current.clone());
            v.rooms = vec![target, current];
            v
        });
        cx.update(|w, cx| {
            w.render_frame(cx);
            w.right_click("room-!one:example.org", cx);
            w.render_frame(cx);
            assert!(w.try_find(("room-edit", 0usize)).is_none());
            view.update(cx, |v, cx| {
                v.manager.rights.name = true;
                cx.notify();
            });
            w.render_frame(cx);
            w.click(("room-edit", 0usize), cx);
            w.render_frame(cx);
            let editor = view.read(cx).manager.editor.as_ref().unwrap();
            assert_eq!(editor.chat.id, "!one:example.org");
            assert!(editor.topic.is_none());
            let input = editor.name.clone().unwrap();
            assert_eq!(input.read(cx).value().as_ref(), "Room");
            input.update(cx, |field, cx| field.set_value("Changed", w, cx));
            w.press("escape", cx);
            let v = view.read(cx);
            assert!(!v.group_editing() && v.panel == Panel::Chats);
            assert_eq!(v.current.as_ref().unwrap().id, "!two:example.org");
            assert_eq!(v.rooms[0].title, "Room");
        });
    }

    #[test]
    fn denied_redaction_discards_the_stale_menu_and_confirmation() {
        use gpui_kit::TestAppContext;
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        app.add_window_view(|w, cx| {
            let mut v = Messenger::new(w, cx);
            v.panel = Panel::Manage;
            let action = Manage::Redact {
                id: "!room:test".into(),
                event: "$msg".into(),
            };
            let choice = Choice {
                member: None,
                label: "Delete".into(),
                action: action.clone(),
                prompt: None,
                confirmation: Some("Delete?".into()),
            };
            v.manager.pages.push((
                Manage::Message {
                    id: "!room:test".into(),
                    event: "$msg".into(),
                    user: "@bob:test".into(),
                },
                Management {
                    space: None,
                    title: "Message".into(),
                    rows: vec![choice.clone()],
                },
            ));
            v.manager.pending = Some((choice, None));
            v.management_failed(&action, super::ChatError::Membership, w, cx);
            assert!(v.manager.pending.is_none() && v.manager.pages.is_empty());
            assert!(v.panel == Panel::Chats);
            assert!(matches!(v.error, Some(super::ChatError::Membership)));
            v
        });
    }

    #[test]
    fn message_details_copy_the_sender_id_even_with_matching_display_names() {
        use gpui_kit::{TestAppContext, test::TestWindowExt};
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let (_view, cx) = app.add_window_view(|w, cx| {
            let mut v = Messenger::new(w, cx);
            v.preview = true;
            v.current = Some(crate::view::tests::room());
            v.panel = Panel::Manage;
            for user in ["@alex:test", "@alex:bridge.test"] {
                v.people.names.insert(user.into(), "Alex".into());
            }
            v.manager.pages.push((
                Manage::Message {
                    id: "!one:example.org".into(),
                    event: "$msg".into(),
                    user: "@alex:bridge.test".into(),
                },
                Management {
                    space: None,
                    title: "Message".into(),
                    rows: vec![],
                },
            ));
            v
        });
        cx.simulate_resize(gpui_kit::size(gpui_kit::px(1040.), gpui_kit::px(740.)));
        cx.update(|w, cx| {
            w.render_frame(cx);
            assert!(
                w.find("info-panel").bounds().left() >= w.find("sidebar-header").bounds().right()
            );
            w.click("copy-matrix-id", cx);
            assert_eq!(
                cx.read_from_clipboard()
                    .and_then(|item| item.text())
                    .as_deref(),
                Some("@alex:bridge.test")
            );
        });
    }

    #[test]
    fn member_direct_action_skips_confirmation_and_closes_only_for_a_ready_chat() {
        use gpui_kit::{TestAppContext, test::TestWindowExt};
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let (view, cx) = app.add_window_view(|w, cx| {
            let mut v = Messenger::new(w, cx);
            v.preview = true;
            let group = crate::view::tests::room();
            let user = "@alex:example.org".to_string();
            v.current = Some(group.clone());
            v.panel = Panel::Manage;
            let info = Choice {
                member: None,
                action: Manage::Info,
                label: user.clone(),
                prompt: None,
                confirmation: None,
            };
            let direct = Choice {
                action: Manage::Direct { user: user.clone() },
                label: "Message".into(),
                confirmation: Some("Confirm".into()),
                ..info.clone()
            };
            v.manager.pages.push((
                Manage::Member { id: group.id, user },
                Management {
                    space: None,
                    title: "Alex".into(),
                    rows: vec![info, direct],
                },
            ));
            v
        });
        cx.update(|w, cx| {
            w.render_frame(cx);
            w.click(("manage", 1usize), cx);
            view.update(cx, |v, cx| {
                assert_eq!(v.manager.selected_row, Some(1));
                assert!(v.manager.pending.is_none());
                // Simulate the result of resolving the member's DM without a live session.
                let mut direct = crate::view::tests::room();
                direct.id = "!direct:example.org".into();
                direct.direct = true;
                v.open_managed_chat(&direct.id, w, cx);
                assert!(v.chat_info_open() && v.panel == Panel::Manage);
                v.rooms.push(direct.clone());
                v.open_managed_chat(&direct.id, w, cx);
                assert!(v.panel == Panel::Chats && v.manager.pages.is_empty());
            });
        });
    }

    #[test]
    fn member_panel_copies_the_full_id_and_leaves_the_conversation_visible() {
        use gpui_kit::{TestAppContext, test::TestWindowExt};
        let user = format!("@{}:example.org", "longname".repeat(12));
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let (view, cx) = app.add_window_view(|w, cx| {
            let mut v = Messenger::new(w, cx);
            v.preview = true;
            v.current = Some(crate::view::tests::room());
            v.panel = Panel::Manage;
            v.manager.pages.push((
                Manage::Member {
                    id: "!one:example.org".into(),
                    user: user.clone(),
                },
                Management {
                    space: None,
                    title: "Alice".into(),
                    rows: vec![],
                },
            ));
            v
        });
        cx.update(|w, cx| {
            w.render_frame(cx);
            w.click("copy-matrix-id", cx);
            assert_eq!(
                cx.read_from_clipboard().and_then(|item| item.text()),
                Some(user)
            );
            assert!(
                w.find("room-settings").bounds().right() <= w.find("info-panel").bounds().left()
            );
            w.click("manage-close", cx);
            assert!(view.read(cx).panel == Panel::Chats);
        });
    }

    #[test]
    fn gallery_keeps_the_profile_and_excludes_composer_actions() {
        use gpui_kit::{TestAppContext, test::TestWindowExt};
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let (view, cx) = app.add_window_view(|w, cx| {
            let mut v = Messenger::new(w, cx);
            v.preview = true;
            let room = crate::view::tests::room();
            v.panel = Panel::Manage;
            v.manager.pages.push((
                Manage::Room {
                    id: room.id.clone(),
                },
                Management {
                    space: None,
                    title: room.title.clone(),
                    rows: vec![],
                },
            ));
            v.current = Some(room);
            v.show_media(w, cx);
            v
        });
        cx.update(|w, cx| {
            w.render_frame(cx);
            assert!(w.try_find("latest-media").is_some());
            assert!(w.try_find("location").is_none());
            assert!(w.try_find("sidebar-header").is_some());
            w.press("escape", cx);
            assert!(view.read(cx).media.is_none());
            assert_eq!(view.read(cx).info_depth(), 1);
        });
    }

    #[test]
    fn compact_profile_fills_window_and_gives_alerts_a_separate_row() {
        use gpui_kit::{TestAppContext, px, size, test::TestWindowExt};
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let (_, cx) = app.add_window_view(|w, cx| {
            let mut v = Messenger::new(w, cx);
            v.preview = true;
            let room = crate::view::tests::room();
            v.panel = Panel::Manage;
            v.manager.pages.push((
                Manage::Room {
                    id: room.id.clone(),
                },
                Management {
                    space: None,
                    title: room.title.clone(),
                    rows: vec![],
                },
            ));
            v.current = Some(room.clone());
            v.rooms.push(room);
            v
        });
        for width in [420., 1040., 1440.] {
            cx.simulate_resize(size(px(width), px(480.)));
            cx.update(|w, cx| {
                w.render_frame(cx);
                let panel = w.find("info-panel").bounds();
                if width == 420. {
                    assert_eq!(panel.size.width, px(width));
                }
                let mute = w.find("info-mute").bounds();
                assert!(mute.size.width >= panel.size.width - px(64.));
                assert!(mute.bottom() <= w.find("room-options").bounds().top());
            });
        }
    }

    #[test]
    fn search_stays_in_the_header_and_preserves_the_draft() {
        use gpui_kit::{TestAppContext, test::TestWindowExt};
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let (view, cx) = app.add_window_view(|w, cx| {
            let mut v = Messenger::new(w, cx);
            v.preview = true;
            v.panel = Panel::Manage;
            v.draft
                .update(cx, |field, cx| field.set_value("unfinished", w, cx));
            let room = crate::view::tests::room();
            v.manager.pages.push((
                Manage::Room {
                    id: room.id.clone(),
                },
                Management {
                    space: None,
                    title: room.title.clone(),
                    rows: vec![],
                },
            ));
            v.current = Some(room.clone());
            v.rooms.push(room);
            v
        });
        cx.update(|w, cx| {
            w.render_frame(cx);
            assert!(w.try_find("room-search").is_none());
            w.click("manage-close", cx);
            w.render_frame(cx);
            w.click("find", cx);
            let v = view.read(cx);
            assert!(v.panel == Panel::Chats && v.query.is_some());
            assert!(v.manager.pages.is_empty());
            assert_eq!(v.draft.read(cx).value().as_ref(), "unfinished");
        });
    }

    #[test]
    fn back_from_profile_restores_settings_but_organization_returns_to_chat() {
        use gpui_kit::{TestAppContext, test::TestWindowExt};
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let (view, cx) = app.add_window_view(|w, cx| {
            let mut v = Messenger::new(w, cx);
            v.panel = Panel::Manage;
            v.in_settings = true;
            v.preview = true;
            v.manager.from_settings = Some(Panel::Account);
            v.manager.pages.push((
                Manage::Profile,
                Management {
                    space: None,
                    title: "Profile".into(),
                    rows: vec![],
                },
            ));
            v
        });
        cx.update(|w, cx| {
            w.render_frame(cx);
            assert!(w.try_find("profile-sheet").is_some());
            w.press("escape", cx);
            assert!(view.read(cx).panel == Panel::Account);
            assert!(view.read(cx).manager.from_settings.is_none());
            view.update(cx, |v, cx| {
                v.panel = Panel::Manage;
                v.manager.pages.push((
                    Manage::Home,
                    Management {
                        space: None,
                        title: "Home".into(),
                        rows: vec![],
                    },
                ));
                v.management_back(w, cx);
                assert!(v.panel == Panel::Chats);
            });
        });
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn left_drawer_clears_window_controls() {
        use gpui_kit::{TestAppContext, px, size, test::TestWindowExt};
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let (_, cx) = app.add_window_view(|w, cx| {
            let mut v = Messenger::new(w, cx);
            v.panel = Panel::Manage;
            v.manager.pages.push((
                Manage::Home,
                Management {
                    space: None,
                    title: "Организация".into(),
                    rows: vec![],
                },
            ));
            v
        });
        for width in [1100., 375.] {
            cx.simulate_resize(size(px(width), px(600.)));
            cx.update(|w, cx| {
                w.render_frame(cx);
                let back = w.find("manage-back").bounds();
                let close = w.find("manage-close").bounds();
                assert!(back.left() >= px(80.), "{back:?}");
                assert!(back.right() < close.left());
                assert!(close.right() <= w.find("info-panel").bounds().right());
            });
        }
    }

    #[test]
    fn escape_cancels_the_prompt_without_running_the_room_action() {
        use gpui_kit::{TestAppContext, test::TestWindowExt};
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let (view, cx) = app.add_window_view(|w, cx| {
            let mut v = Messenger::new(w, cx);
            v.panel = Panel::Manage;
            v.manager.pages.push((
                Manage::Home,
                Management {
                    space: None,
                    title: "Room".into(),
                    rows: vec![],
                },
            ));
            v.manager.pending = Some((
                Choice {
                    member: None,
                    label: "Leave".into(),
                    action: Manage::Leave {
                        id: "!room:server".into(),
                    },
                    prompt: None,
                    confirmation: Some("Leave?".into()),
                },
                None,
            ));
            v
        });
        cx.update(|window, cx| {
            window.render_frame(cx);
            window.focus_next(cx);
            window.render_frame(cx);
            window.press("escape", cx);
            window.render_frame(cx);
            assert!(view.read(cx).manager.pending.is_none());
            assert_eq!(view.read(cx).manager.pages.len(), 1);
            assert!(window.try_find("manage-back").is_some());
        });
    }

    #[test]
    fn switching_accounts_discards_confirmation_and_draft_before_showing_login() {
        use gpui_kit::{TestAppContext, test::TestWindowExt};
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let (view, cx) = app.add_window_view(|window, cx| {
            let mut v = Messenger::new(window, cx);
            v.panel = Panel::Manage;
            v.manager.pages.push((
                Manage::Home,
                Management {
                    space: None,
                    title: "Private".into(),
                    rows: vec![],
                },
            ));
            v.manager.pending = Some((
                Choice {
                    member: None,
                    label: "Покинуть".into(),
                    action: Manage::Leave {
                        id: "!private:host".into(),
                    },
                    prompt: None,
                    confirmation: Some("Выйти?".into()),
                },
                None,
            ));
            v.drafts.insert("!private:host".into(), Draft::default());
            v.draft
                .update(cx, |field, cx| field.set_value("private", window, cx));
            v.reply = Some("$event".into());
            v
        });
        cx.update(|window, cx| {
            window.render_frame(cx);
            assert!(window.try_find("apply").is_some());
            view.update(cx, |v, cx| {
                v.clear_account(window, cx);
                cx.notify();
            });
            window.render_frame(cx);
            assert!(window.try_find("apply").is_none());
            assert!(window.try_find("saved").is_none());
            assert!(window.try_find("check-server").is_some());
            let v = view.read(cx);
            assert!(v.manager.pages.is_empty() && v.manager.pending.is_none());
            assert!(v.drafts.is_empty() && v.draft.read(cx).value().is_empty());
            assert!(v.reply.is_none());
        });
    }
}
