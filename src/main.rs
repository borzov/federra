//! GPUI desktop shell.
#![cfg_attr(
    all(target_os = "windows", not(debug_assertions)),
    windows_subsystem = "windows"
)]
#![forbid(unsafe_code)]
use element_native::{
    Chat, ChatError, Connection, History, LoginTarget, Post, Session, Timeline, discover_login,
    forget_local_device, tr,
};
use gpui_kit::{
    component::{
        button::*,
        input::{Input, InputEvent, InputState, Textarea, TextareaState},
    },
    prelude::*,
    *,
};
use std::{collections::HashMap, sync::Arc};

#[derive(Default)]
struct Draft {
    html: Option<String>,
    text: SharedString,
    selections: Vec<(std::ops::Range<usize>, bool)>,
    reply: Option<String>,
}

#[derive(Clone, Copy, PartialEq)]
enum Panel {
    Chats,
    General,
    Account,
    Security,
    Shortcuts,
    Notifications,
    Appearance,
    Backup,
    Recover,
    Devices,
    Start,
    Manage,
    Logout,
    DeleteAccount,
    Forget,
}

struct Unread {
    index: usize,
    count: usize,
}

// Retain at most one recent tail. Never cache pending sends or archive results.
struct RecentHistory {
    room: String,
    account_epoch: u64,
    posts: Vec<Post>,
    people: element_native::RoomPeople,
    unread: Option<Unread>,
    call_end: Option<String>,
    older: bool,
}

struct Messenger {
    call_timer: Option<Task<()>>,
    room_settings: Option<room_settings::RoomSettings>,
    pin: Entity<InputState>,
    pin_confirm: Entity<InputState>,
    privacy: privacy::Privacy,
    focus: FocusHandle,
    drawer_focus: FocusHandle,
    menu_focus: FocusHandle,
    menu_return: Option<FocusHandle>,
    settings_window: Option<AnyWindowHandle>,
    room_settings_window: Option<(String, AnyWindowHandle)>,
    settings_view: Option<WeakEntity<Self>>,
    settings_name: Option<String>,
    start_language: Option<String>,
    opening_settings: bool,
    in_settings: bool,
    settings_history: settings::Navigation,
    images: images::Images,
    profiles: profiles::Picker,
    account_epoch: u64,
    locations: HashMap<String, profiles::Location>,
    desktop: desktop_notifications::Desktop,
    profile_name: Entity<InputState>,
    account: Entity<InputState>,
    server: Entity<InputState>,
    target: Option<Arc<LoginTarget>>,
    registration: Option<Entity<InputState>>,
    sso: Option<account::BrowserAttempt>,
    timed_out: Option<bool>,
    manual_server: bool,
    terms_accepted: bool,
    show_accounts: bool,
    local_data: bool,
    locked: Option<Arc<element_native::LockedDevice>>,
    parked_slot: Option<String>,
    show_recovery: bool,
    trusted_device: bool,
    password: Entity<InputState>,
    deletion: Option<Arc<element_native::DeletionChallenge>>,
    formatting: composing::Editors,
    revealed_spoilers: std::collections::HashSet<String>,
    draft: Entity<TextareaState>,
    composer_limit: Option<(EntityId, usize)>,
    address: Entity<InputState>,
    group_name: Entity<InputState>,
    creating_group: bool,
    room_review: Option<String>,
    group_members: Vec<Entity<InputState>>,
    shortcut_search: Entity<InputState>,
    keyword_input: Entity<InputState>,
    global: Option<global_search::Global>,
    search_visible: bool,
    invitation: Option<Chat>,
    search: Entity<InputState>,
    #[cfg(feature = "desktop-tests")]
    preview: bool,
    session: Option<Arc<Session>>,
    rooms: Vec<Chat>,
    sidebar: view::SidebarState,
    rooms_only: bool,
    positions: HashMap<String, (String, Pixels)>,
    connection: Option<Connection>,
    revision: u64,
    rooms_loading: Option<u64>,
    panel: Panel,
    motion: motion::Motion,
    navigation: motion::Navigation,
    appearance: appearance::Appearance,
    manager: management::Manager,
    space_return: Option<management::Manager>,
    accounts: Option<Vec<element_native::LocalAccount>>,
    devices: device_panel::DevicePanel,
    restored: bool,
    recovery: Entity<InputState>,
    key_passphrase: Entity<InputState>,
    key_confirmation: Entity<InputState>,
    key_file_note: Option<String>,
    backup_draft: Option<Arc<element_native::BackupDraft>>,
    recovery_pending: bool,
    recovery_deferred: bool,
    backup_status: Option<Result<bool, ChatError>>,
    backup_note: Option<&'static str>,
    show_alerts: bool,
    archive_task: Option<Task<()>>,
    query: Option<chat_header::ChatQuery>,
    found: Option<String>,
    return_to: Option<chat_header::ReadingPosition>,
    no_results: bool,
    drafts: HashMap<String, Draft>,
    draft_revision: u64,
    draft_watch: Option<Task<()>>,
    reply: Option<String>,
    selected_posts: std::collections::HashSet<String>,
    last_selected: Option<String>,
    confirm_bulk_delete: bool,
    room_menu: Option<(String, Point<Pixels>)>,
    reader_list: Option<(String, bool)>,
    action_menu: Option<(String, Point<Pixels>)>,
    pending_delete: Option<String>,
    inspected_event: Option<(element_native::EventInspection, bool)>,
    reaction_target: Option<String>,
    emoji_picker: bool,
    copied_tag: Option<(String, u64)>,
    copied_seq: u64,
    archive: Option<element_native::ArchiveHit>,
    suggestions: mention_panel::Suggestions,
    space_key: Option<(std::time::Instant, EntityId, usize)>,
    player: Option<playback::Player>,
    media: Option<media_panel::Panel>,
    transfer: Option<Arc<element_native::Transfer>>,
    poll_draft: Option<poll_panel::PollDraft>,
    confirm_end_poll: Option<String>,
    people: element_native::RoomPeople,
    first_unread: Option<Unread>,
    read_target: Option<String>,
    auto_read: Option<String>,
    call_end: Option<String>,
    typing_sent: Option<(String, std::time::Instant)>,
    pins: pin_panel::Pins,
    forward: Option<forward_panel::Forward>,
    thread: Option<thread_panel::Discussion>,
    editing: Option<(String, Entity<TextareaState>)>,
    timeline: Option<Arc<Timeline>>,
    older: bool,
    loading_older: bool,
    auto_older: bool,
    loading_history: bool,
    history_delay: Option<Task<()>>,
    recent_history: Option<RecentHistory>,
    current: Option<Chat>,
    posts: Vec<Post>,
    pending: Vec<element_native::PendingMessage>,
    busy: bool,
    changing_account: bool,
    error: Option<ChatError>,
    scroll: ListState,
}

impl Messenger {
    fn message_input(w: &mut Window, cx: &mut Context<TextareaState>) -> TextareaState {
        TextareaState::new(w, cx)
            .auto_grow(1, 6)
            .submit_on_enter(true)
    }

    fn room_search(
        only_rooms: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<InputState> {
        let search = cx.new(|cx| {
            InputState::new(window, cx).placeholder(if only_rooms {
                tr::filter_by_chat_name()
            } else {
                tr::search_title()
            })
        });
        cx.subscribe_in(&search, window, |v, input, event: &InputEvent, w, cx| {
            if matches!(event, InputEvent::Blur) && *input == v.search {
                v.sidebar.search_choice = None;
                cx.notify();
            } else if matches!(event, InputEvent::Change) {
                if *input == v.search {
                    v.sidebar.search_choice = None;
                    v.search_changed(w, cx);
                    v.sidebar
                        .search_scroll
                        .scroll_to_item_strict(0, ScrollStrategy::Top);
                }
                cx.notify();
            } else if matches!(
                event,
                InputEvent::PressEnter {
                    secondary: false,
                    shift: false
                }
            ) && v.panel == Panel::Chats
                && !input.read(cx).value().trim().is_empty()
            {
                if v.forward.is_some() {
                    return v.choose_destination(input, w, cx);
                }
                if *input != v.search || v.media.is_some() {
                    return;
                }
                if v.global.is_some() {
                    return v.choose_global(w, cx);
                }
                let selected = v.search_result(cx).cloned();
                if let Some(chat) = selected {
                    v.open(chat, w, cx);
                }
            }
        })
        .detach();
        search
    }

    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = Self::room_search(false, window, cx);
        let draft = cx.new(|cx| Self::message_input(window, cx).placeholder(crate::tr::message()));
        Self::watch_format(&draft, cx);
        cx.subscribe_in(&draft, window, |view, _, event: &InputEvent, window, cx| {
            if view.appearance.sends(event)
                && view.panel == Panel::Chats
                && !view.has_modal_overlay()
            {
                if view.consume_mention_enter() {
                    return;
                }
                view.send(window, cx);
            } else if matches!(event, InputEvent::Change) {
                view.sync_format(&view.draft.clone(), window, cx);
                view.save_draft(cx);
                view.suggest(window, cx);
                let active = !view.draft.read(cx).value().trim().is_empty();
                view.notify_typing(active, cx);
            }
        })
        .detach();
        let pin = cx.new(|cx| {
            InputState::new(window, cx)
                .masked(true)
                .placeholder(tr::pin_or_passphrase_hint())
        });
        cx.subscribe_in(&pin, window, |v, _, event: &InputEvent, w, cx| {
            if v.privacy.locked && matches!(event, InputEvent::PressEnter { shift: false, .. }) {
                v.unlock(w, cx);
            }
        })
        .detach();
        let keyword_input = cx.new(|cx| InputState::new(window, cx).placeholder(tr::add_keyword()));
        cx.subscribe_in(&keyword_input, window, |v, _, event: &InputEvent, w, cx| {
            if matches!(event, InputEvent::PressEnter { shift: false, .. })
                && v.panel == Panel::Notifications
            {
                v.add_notification_keyword(w, cx);
            } else if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        })
        .detach();
        let key_passphrase = cx.new(|cx| {
            InputState::new(window, cx)
                .masked(true)
                .placeholder(tr::key_file_passphrase())
        });
        let key_confirmation = cx.new(|cx| {
            InputState::new(window, cx)
                .masked(true)
                .placeholder(tr::repeat_key_password())
        });
        let view = Self {
            pin,
            keyword_input,
            key_passphrase,
            key_confirmation,
            key_file_note: None,
            pin_confirm: cx.new(|cx| {
                InputState::new(window, cx)
                    .masked(true)
                    .placeholder(tr::repeat_pin_or_passphrase())
            }),
            formatting: Default::default(),
            revealed_spoilers: Default::default(),
            #[cfg(feature = "desktop-tests")]
            preview: false,
            focus: cx.focus_handle(),
            room_settings: None,
            privacy: Default::default(),
            settings_window: None,
            room_settings_window: None,
            settings_view: None,
            settings_name: None,
            start_language: None,
            opening_settings: false,
            in_settings: false,
            settings_history: Default::default(),
            drawer_focus: cx.focus_handle(),
            menu_focus: cx.focus_handle(),
            menu_return: None,
            images: Default::default(),
            restored: false,
            manager: Default::default(),
            space_return: None,
            accounts: None,
            profiles: Default::default(),
            account_epoch: 0,
            locations: Default::default(),
            desktop: Default::default(),
            address: cx.new(|cx| {
                InputState::new(window, cx).placeholder(crate::tr::user_server_or_room_server())
            }),
            group_name: cx
                .new(|cx| InputState::new(window, cx).placeholder(crate::tr::group_name())),
            creating_group: false,
            room_review: None,
            group_members: vec![],
            shortcut_search: Self::shortcut_search(window, cx),
            global: None,
            search_visible: true,
            invitation: None,
            rooms_only: false,
            positions: HashMap::new(),
            show_alerts: false,
            archive_task: None,
            query: None,
            found: None,
            return_to: None,
            no_results: false,
            drafts: HashMap::new(),
            draft_revision: 0,
            draft_watch: None,
            reply: None,
            selected_posts: Default::default(),
            last_selected: None,
            confirm_bulk_delete: false,
            reader_list: None,
            action_menu: None,
            room_menu: None,
            pending_delete: None,
            inspected_event: None,
            reaction_target: None,
            emoji_picker: false,
            copied_tag: None,
            copied_seq: 0,
            archive: None,
            suggestions: Default::default(),
            space_key: None,
            player: None,
            media: None,
            transfer: None,
            poll_draft: None,
            confirm_end_poll: None,
            people: Default::default(),
            first_unread: None,
            read_target: None,
            auto_read: None,
            call_end: None,
            typing_sent: None,
            pins: Default::default(),
            forward: None,
            thread: None,
            editing: None,
            timeline: None,
            older: false,
            loading_older: false,
            auto_older: false,
            loading_history: false,
            history_delay: None,
            recent_history: None,
            panel: Panel::Chats,
            motion: Default::default(),
            navigation: Default::default(),
            appearance: Default::default(),
            devices: Default::default(),
            backup_draft: None,
            recovery_pending: false,
            recovery_deferred: false,
            backup_status: None,
            backup_note: None,
            recovery: cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder(crate::tr::recovery_key())
                    .masked(true)
            }),
            profile_name: cx
                .new(|cx| InputState::new(window, cx).placeholder(tr::profile_local_name())),
            account: cx.new(|cx| InputState::new(window, cx).placeholder("@user:example.org")),
            target: None,
            registration: None,
            sso: None,
            timed_out: None,
            manual_server: false,
            terms_accepted: false,
            show_accounts: false,
            local_data: false,
            locked: None,
            parked_slot: None,
            show_recovery: false,
            trusted_device: false,
            server: cx
                .new(|cx| InputState::new(window, cx).placeholder("https://matrix.example.org")),
            deletion: None,
            password: cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder(crate::tr::password())
                    .masked(true)
            }),
            draft,
            composer_limit: None,
            search,
            call_timer: None,
            session: None,
            rooms: vec![],
            sidebar: Default::default(),
            connection: None,
            revision: 0,
            rooms_loading: None,
            current: None,
            posts: vec![],
            pending: vec![],
            busy: false,
            changing_account: false,
            error: None,
            scroll: scroll::new(),
        };
        for field in [
            &view.account,
            &view.server,
            &view.password,
            &view.address,
            &view.group_name,
            &view.recovery,
            &view.key_passphrase,
            &view.key_confirmation,
        ] {
            Self::form_input(field, window, cx);
        }
        view
    }

    fn form_input(field: &Entity<InputState>, w: &mut Window, cx: &mut Context<Self>) {
        cx.subscribe_in(field, w, |v, source, event: &InputEvent, w, cx| {
            if matches!(event, InputEvent::Change)
                && (*source == v.address
                    || *source == v.recovery
                    || *source == v.key_passphrase
                    || *source == v.key_confirmation
                    || (*source == v.password && v.session.is_none())
                    || *source == v.group_name
                    || v.group_members.contains(source))
            {
                if *source == v.address {
                    v.room_review = None;
                }
                cx.notify();
            }
            if v.busy
                || !matches!(
                    event,
                    InputEvent::PressEnter {
                        secondary: false,
                        shift: false
                    }
                )
            {
                return;
            }
            match v.panel {
                Panel::Start
                    if v.invitation.is_none()
                        && (*source == v.address
                            || *source == v.group_name
                            || v.group_members.contains(source)) =>
                {
                    v.start(v.creating_group, w, cx)
                }
                Panel::Recover | Panel::Backup
                    if *source == v.recovery && v.backup_draft.is_none() =>
                {
                    v.recover(w, cx)
                }
                Panel::Devices if *source == v.password && v.devices.awaiting_password() => {
                    v.revoke(w, cx)
                }
                Panel::DeleteAccount if *source == v.password && v.deletion.is_some() => {
                    v.delete_account(w, cx)
                }
                Panel::Chats if v.session.is_none() && v.restored && v.sso.is_none() => {
                    if v.target.is_none() && (*source == v.account || *source == v.server) {
                        v.check_server(w, cx);
                    } else if v.target.is_some()
                        && (*source == v.password || v.registration.as_ref() == Some(source))
                    {
                        v.sign_in(w, cx);
                    }
                }
                _ => {}
            }
        })
        .detach();
    }

    fn resume(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.run(
            w,
            cx,
            || {
                let (session, locked) = match element_native::desktop_profile()? {
                    Some(element_native::Profile::Active(s)) => (Some(s), None),
                    Some(element_native::Profile::Locked(d)) => (None, Some(d)),
                    None => (None, None),
                };
                let (rooms, drafts) = if let Some(client) = &session {
                    (client.cached_chats()?, client.saved_drafts()?)
                } else {
                    (vec![], vec![])
                };
                Ok((session, rooms, drafts, locked))
            },
            |v, (session, rooms, drafts, locked), w, cx| {
                v.restore_drafts(drafts);
                v.restored = true;
                v.replace_rooms(rooms);
                v.session = session;
                v.locked = locked;
                if v.locked.is_some() {
                    v.connection = Some(Connection::Expired);
                } else if v.session.is_none() {
                    v.login_ready(w, cx);
                } else {
                    v.listen(w, cx);
                    v.restore_location(true, w, cx);
                }
            },
        );
    }

    fn restore_drafts(&mut self, drafts: Vec<element_native::SavedDraft>) {
        self.drafts = drafts
            .into_iter()
            .map(|d| {
                (
                    d.room,
                    Draft {
                        text: d.text.into(),
                        html: d.html,
                        reply: d.reply,
                        ..Default::default()
                    },
                )
            })
            .collect();
    }

    fn recover(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(session) = self.session.clone() else {
            return;
        };
        if self.busy || self.inline_recording() {
            return;
        }
        let key = self.recovery.read(cx).value().to_string();
        if key.trim().is_empty() {
            return;
        }
        self.clear_typing(cx);
        self.backup_note = None;
        self.clear_key_file(w, cx);
        self.recovery
            .update(cx, |field, cx| field.set_value("", w, cx));
        self.run(
            w,
            cx,
            move || session.recover_keys(key),
            |v, _, w, cx| {
                v.recovery_pending = false;
                if v.in_settings {
                    cx.emit(settings::Change::Recovered);
                }
                v.show_recovery = false;
                if v.panel == Panel::Recover {
                    v.panel = Panel::Chats;
                    v.mark_copied("toast-recovery", cx);
                } else if v.panel == Panel::Backup {
                    v.check_backup_status(w, cx);
                }
                v.backup_note = Some(crate::tr::key_accepted_decrypting_history_may_take_time());
                v.refresh(w, cx);
            },
        );
    }

    fn sign_out(&mut self, pause: bool, w: &mut Window, cx: &mut Context<Self>) {
        if self.in_settings {
            cx.emit(settings::Change::SignOut(pause));
            return;
        }
        let session = self.session.clone();
        let slot = session.as_ref().filter(|_| pause).map(|s| s.account_slot());
        #[cfg(target_os = "macos")]
        self.stop_call();
        #[cfg(not(target_os = "macos"))]
        if session.as_ref().is_some_and(|s| s.switch_blocked()) {
            self.error = Some(ChatError::Call);
            cx.notify();
            return;
        }
        if pause {
            self.save_draft(cx);
        }
        self.run_account_change(
            w,
            cx,
            move || match session {
                Some(client) if pause => client.pause_account(),
                Some(client) => client.logout(),
                None => forget_local_device(),
            },
            move |v, _, w, cx| {
                if pause {
                    v.remember_location();
                } else {
                    v.locations.clear();
                }
                v.desktop.reset();
                v.clear_account(w, cx);
                v.parked_slot = slot;
                v.login_ready(w, cx);
            },
        );
    }

    fn has_modal_overlay(&self) -> bool {
        (self.media.is_some() && !self.inline_recording())
            || self.forward.is_some()
            || self.inspected_event.is_some()
    }

    fn timeline_obscured(&self) -> bool {
        self.has_modal_overlay() || self.thread.is_some() || self.archive.is_some()
    }

    fn clear_popups(&mut self) {
        self.reader_list = None;
        self.action_menu = None;
        self.room_menu = None;
        self.pending_delete = None;
        self.confirm_bulk_delete = false;
        self.inspected_event = None;
        self.reaction_target = None;
        self.emoji_picker = false;
        self.show_alerts = false;
        self.read_target = None;
        self.pins.expanded = false;
        self.pins.confirm = None;
        self.confirm_end_poll = None;
    }

    fn mark_copied(&mut self, tag: impl Into<String>, cx: &mut Context<Self>) {
        self.copied_seq = self.copied_seq.wrapping_add(1);
        let seq = self.copied_seq;
        self.copied_tag = Some((tag.into(), seq));
        cx.notify();
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(1600))
                .await;
            let _ = this.update(cx, |v, cx| {
                if v.copied_tag.as_ref().is_some_and(|(_, s)| *s == seq) {
                    v.copied_tag = None;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn is_copied(&self, tag: &str) -> bool {
        self.copied_tag.as_ref().is_some_and(|(t, _)| t == tag)
    }

    fn clear_transient_state(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        base::TextSelection::clear(w, cx);
        self.panel = Panel::Chats;
        self.room_settings = None;
        self.motion = Default::default();
        self.navigation = Default::default();
        self.recent_history = None;
        self.history_delay = None;
        self.manager = Default::default();
        self.space_return = None;
        self.devices = Default::default();
        self.deletion = None;
        self.password.update(cx, |f, cx| f.set_value("", w, cx));
        self.global = None;
        self.revision += 1;
        self.rooms_loading = None;
        self.loading_older = false;
        self.auto_older = false;
        self.loading_history = false;
        self.older = false;
        self.clear_selection_state();
        self.images.clear(cx);
        self.player = None;
        self.media = None;
        if let Some(request) = &self.transfer {
            request.cancel();
        }
        self.backup_draft = None;
        self.backup_status = None;
        self.backup_note = None;
        self.clear_key_file(w, cx);
        self.recovery_pending = false;
        self.recovery_deferred = false;
        self.show_recovery = false;
        self.revealed_spoilers.clear();
        self.formatting.link = None;
        self.clear_popups();
        self.invitation = None;
        self.sidebar.search_choice = None;
        self.show_alerts = false;
        self.first_unread = None;
        self.read_target = None;
        self.auto_read = None;
        self.call_end = None;
        self.pins = Default::default();
        self.forward = None;
        self.editing = None;
        self.thread = None;
        self.suggestions = Default::default();
        self.space_key = None;
        self.poll_draft = None;
        self.close_search();
        self.recovery
            .update(cx, |field, cx| field.set_value("", w, cx));
    }

    fn clear_account(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.clear_transient_state(w, cx);
        self.account_epoch += 1;
        self.desktop.preview = None;
        self.busy = false;
        self.changing_account = false;
        self.transfer = None;
        self.profiles = Default::default();
        self.settings_name = None;
        for handle in [
            self.settings_window.take(),
            self.room_settings_window.take().map(|(_, h)| h),
        ]
        .into_iter()
        .flatten()
        {
            let _ = handle.update(cx, |_, w, _| w.remove_window());
        }
        self.accounts = None;
        self.show_accounts = false;
        self.locked = None;
        self.local_data = false;
        self.manual_server = false;
        self.parked_slot = None;
        self.trusted_device = false;
        self.creating_group = false;
        self.group_members.clear();
        self.room_review = None;
        self.search_visible = true;
        self.connection = None;
        self.session = None;
        self.target = None;
        self.terms_accepted = false;
        self.people = Default::default();
        self.timeline = None;
        self.current = None;
        self.replace_rooms(vec![]);
        self.posts.clear();
        self.pending.clear();
        self.rooms_only = false;
        self.positions.clear();
        self.sidebar = Default::default();
        self.draft_watch = None;
        self.drafts.clear();
        self.formatting = Default::default();
        self.reply = None;
        self.restored = true;
        self.draft
            .update(cx, |field, cx| field.set_value("", w, cx));
        for input in [
            &self.search,
            &self.profile_name,
            &self.account,
            &self.server,
            &self.address,
            &self.group_name,
        ] {
            input.update(cx, |field, cx| field.set_value("", w, cx));
        }
    }

    fn run<T: Send + 'static>(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        job: impl FnOnce() -> Result<T, ChatError> + Send + 'static,
        done: impl FnOnce(&mut Self, T, &mut Window, &mut Context<Self>) + 'static,
    ) {
        self.run_guarded(false, false, window, cx, job, done);
    }

    fn run_from_recorder<T: Send + 'static>(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        job: impl FnOnce() -> Result<T, ChatError> + Send + 'static,
        done: impl FnOnce(&mut Self, T, &mut Window, &mut Context<Self>) + 'static,
    ) {
        self.run_guarded(false, true, window, cx, job, done);
    }

    fn run_account_change<T: Send + 'static>(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        job: impl FnOnce() -> Result<T, ChatError> + Send + 'static,
        done: impl FnOnce(&mut Self, T, &mut Window, &mut Context<Self>) + 'static,
    ) {
        self.run_guarded(true, false, window, cx, job, done);
    }

    fn run_guarded<T: Send + 'static>(
        &mut self,
        changing_account: bool,
        allow_recording: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
        job: impl FnOnce() -> Result<T, ChatError> + Send + 'static,
        done: impl FnOnce(&mut Self, T, &mut Window, &mut Context<Self>) + 'static,
    ) {
        if self.busy || (!allow_recording && self.inline_recording()) {
            return;
        }
        self.clear_typing(cx);
        self.busy = true;
        self.changing_account = changing_account;
        if self.changing_account {
            self.focus.focus(window, cx);
        }
        self.error = None;
        let session = self.session.as_ref().map(Arc::downgrade);
        let epoch = self.account_epoch;
        let had_session = session.is_some();
        let was_expired = self.connection == Some(Connection::Expired);
        cx.notify();
        let task = cx.background_spawn(async move { job() });
        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            let _ = this.update_in(cx, |view, window, cx| {
                let session_changed = if had_session {
                    !view
                        .session
                        .as_ref()
                        .zip(session.as_ref())
                        .is_some_and(|(cur, orig)| Arc::downgrade(cur).ptr_eq(orig))
                } else {
                    view.session.is_some()
                };
                if session_changed || epoch != view.account_epoch {
                    return;
                }
                view.busy = false;
                view.changing_account = false;
                view.transfer = None;
                let expired_mid_flight = !changing_account
                    && !was_expired
                    && view.connection == Some(Connection::Expired);
                if !expired_mid_flight {
                    match result {
                        Ok(value) => done(view, value, window, cx),
                        Err(err) => view.error = Some(err),
                    }
                    view.follow_notice(window, cx);
                    if view.recovery_deferred {
                        view.offer_recovery(window, cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn show(&mut self, mut page: History) {
        // A queue acknowledgement can precede the next sync. Keep only the
        // flying row until its event arrives or the animation finishes.
        if let Some(send) = &mut self.motion.outgoing {
            send.bridging = false;
            if self.posts.last().map(|p| &p.id) == page.posts.last().map(|p| &p.id)
                && !page.pending.iter().any(|p| p.id == send.id)
                && let Some(item) = self.pending.iter().find(|p| p.id == send.id && !p.failed)
            {
                page.pending.push(item.clone());
                send.bridging = true;
            }
        }
        scroll::update(&self.scroll, &self.posts, self.older, &page);
        let unread = page.first_unread.as_ref().and_then(|id| {
            let index = page.posts.iter().rposition(|post| &post.id == id)?;
            let count = page.posts[index..]
                .iter()
                .filter(|post| post.system.is_none() && !post.mine && post.thread_root.is_none())
                .count();
            Some(Unread { index, count })
        });
        if self.first_unread.as_ref().map(|u| u.index) != unread.as_ref().map(|u| u.index)
            || self.people.names != page.people.names
            || self.people.trust.unsigned_users != page.people.trust.unsigned_users
        {
            self.scroll.remeasure();
        }
        self.people = page.people;
        self.first_unread = unread;
        self.call_end = page.call_end;
        self.older = page.has_older;
        self.pins.allowed = page.can_pin;
        self.pins.total = page.pin_count;
        if self.pins.ids != page.pinned_ids {
            self.pins.fetch_gen = self.pins.fetch_gen.wrapping_add(1);
            self.pins.fetched_key = None;
            self.pins.ids = page.pinned_ids;
        }
        if page.pin_count == 0 {
            self.pins.ids.clear();
            self.pins.cached.clear();
            self.pins.fetched_key = None;
        } else {
            let remote_ids = &page.pinned_remote;
            let mut merged = page.pinned_posts;
            for existing in self.pins.cached.drain(..) {
                if remote_ids.iter().any(|id| id == &existing.id)
                    && !page.posts.iter().any(|p| p.id == existing.id)
                    && !merged.iter().any(|p| p.id == existing.id)
                {
                    merged.push(existing);
                }
            }
            merged.retain(|p| {
                self.pins.ids.iter().any(|id| id == &p.id)
                    && !page.posts.iter().any(|q| q.id == p.id)
            });
            self.pins.cached = merged;
        }
        if !self.selected_posts.is_empty() {
            self.selected_posts = page
                .posts
                .iter()
                .filter(|p| {
                    p.system.is_none() && !p.undecrypted && self.selected_posts.contains(&p.id)
                })
                .map(|p| p.id.clone())
                .collect();
            if self.selected_posts.is_empty() {
                self.last_selected = None;
                self.confirm_bulk_delete = false;
            } else if self
                .last_selected
                .as_ref()
                .is_some_and(|id| !self.selected_posts.contains(id))
            {
                self.last_selected = None;
            }
        }
        if let Some((id, _)) = &self.reader_list
            && !page
                .posts
                .iter()
                .any(|post| &post.id == id && (post.reader_count > 0 || post.activity_count > 0))
        {
            self.reader_list = None;
        }
        if let Some((id, _)) = &self.action_menu
            && !page.posts.iter().any(|post| &post.id == id)
        {
            self.action_menu = None;
            self.pending_delete = None;
            self.confirm_bulk_delete = false;
            self.inspected_event = None;
        }
        self.posts = page.posts;
        self.pending = page.pending;
    }

    fn switch_draft(&mut self, room: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(previous) = &self.current {
            if previous.id == room {
                self.draft.update(cx, |field, cx| field.focus(window, cx));
                return;
            }
            let text = self.draft.read(cx).value();
            if !text.is_empty() || self.reply.is_some() {
                self.drafts.insert(
                    previous.id.clone(),
                    Draft {
                        text,
                        html: self.document(&self.draft, cx).draft_html(),
                        selections: self.draft.read(cx).selections(),
                        reply: self.reply.take(),
                    },
                );
            }
        }
        let draft = self.drafts.remove(room).unwrap_or_default();
        self.draft.update(cx, |field, cx| {
            let end = draft.text.len();
            field.set_value(draft.text, window, cx);
            if draft.selections.is_empty() {
                field.set_selected_range(end..end, cx);
            } else {
                field.set_selections(draft.selections, cx);
            }
            field.focus(window, cx);
        });
        self.restore_format(&self.draft.clone(), draft.html.as_deref(), cx);
        self.reply = draft.reply;
    }

    fn notify_typing(&mut self, typing: bool, cx: &mut Context<Self>) {
        if typing && !self.appearance.send_typing {
            return;
        }
        let Some(session) = self.session.clone() else {
            return;
        };
        let Some(room_id) = self.current.as_ref().map(|c| c.id.clone()) else {
            return;
        };
        if typing {
            if self.typing_sent.as_ref().is_some_and(|(id, at)| {
                id == &room_id && at.elapsed() < std::time::Duration::from_secs(4)
            }) {
                return;
            }
            self.typing_sent = Some((room_id.clone(), std::time::Instant::now()));
        } else {
            let Some((prev, _)) = self.typing_sent.take() else {
                return;
            };
            if prev != room_id {
                let s = session.clone();
                cx.background_executor()
                    .spawn(async move {
                        let _ = s.send_typing(prev, false);
                    })
                    .detach();
                return;
            }
        }
        cx.background_executor()
            .spawn(async move {
                let _ = session.send_typing(room_id, typing);
            })
            .detach();
    }

    fn clear_typing(&mut self, cx: &mut Context<Self>) {
        let Some((room_id, _)) = self.typing_sent.take() else {
            return;
        };
        if let Some(session) = self.session.clone() {
            cx.background_executor()
                .spawn(async move {
                    let _ = session.send_typing(room_id, false);
                })
                .detach();
        }
    }

    fn open(&mut self, chat: Chat, window: &mut Window, cx: &mut Context<Self>) {
        self.open_at(chat, None, window, cx);
    }

    fn switch_history(&mut self, room: &str, restore: bool) {
        let recent = self
            .recent_history
            .take()
            .filter(|h| restore && h.room == room && h.account_epoch == self.account_epoch);
        if let Some(previous) = &self.current
            && !self.loading_history
            && self.scroll.is_following_tail()
            && (1..=100).contains(&self.posts.len())
        {
            self.recent_history = Some(RecentHistory {
                room: previous.id.clone(),
                account_epoch: self.account_epoch,
                posts: std::mem::take(&mut self.posts),
                people: std::mem::take(&mut self.people),
                unread: self.first_unread.take(),
                call_end: self.call_end.take(),
                older: self.older,
            });
        }
        self.motion = Default::default();
        self.pins = Default::default();
        self.pending.clear();
        self.scroll = scroll::new();
        if let Some(h) = recent {
            self.posts = h.posts;
            self.people = h.people;
            self.first_unread = h.unread;
            self.call_end = h.call_end;
            self.older = h.older;
            scroll::update_items(&self.scroll, &[], false, &self.posts, self.older);
        } else {
            self.posts.clear();
            self.people = Default::default();
            self.first_unread = None;
            self.call_end = None;
            self.older = false;
        }
    }

    fn open_at(
        &mut self,
        chat: Chat,
        hit: Option<element_native::ArchiveHit>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(session) = self.session.clone() else {
            return;
        };
        if self.busy || self.inline_recording() {
            return;
        }
        self.clear_typing(cx);
        base::TextSelection::clear(window, cx);
        self.sidebar.search_choice = None;
        if self.media.as_ref().is_some_and(|p| p.gallery) {
            self.media = None;
        }
        if self.panel == Panel::Manage && self.chat_info_open() {
            self.close_drawer(window, cx);
        }
        if chat.space && !chat.invited {
            self.manage(
                element_native::Manage::Room { id: chat.id },
                String::new(),
                window,
                cx,
            );
            return;
        }
        if chat.invited {
            self.panel = Panel::Start;
            self.invitation = Some(chat);
            cx.notify();
            return;
        }
        if let Some(previous) = &self.current
            && !(self.loading_history && self.posts.is_empty())
        {
            if let Some(chat_header::ReadingPosition::Event(event, offset)) =
                self.return_to.take().or_else(|| self.reading_position())
            {
                self.positions.insert(previous.id.clone(), (event, offset));
            } else {
                self.positions.remove(&previous.id);
            }
        }
        self.space_return = None;
        self.rooms_only = false;
        let saved = self.positions.get(&chat.id).cloned();
        self.watch_drafts(&session, window, cx);
        self.switch_draft(&chat.id, window, cx);
        let same_room = self
            .current
            .as_ref()
            .is_some_and(|previous| previous.id == chat.id);
        let timeline = Timeline::new(session, chat.id.clone());
        self.revealed_spoilers.clear();
        self.formatting.link = None;
        self.clear_popups();
        self.read_target = None;
        self.auto_read = None;
        self.editing = None;
        self.close_search();
        self.show_alerts = false;
        self.thread = None;
        self.suggestions = Default::default();
        self.space_key = None;
        self.player = None;
        self.media = None;
        self.poll_draft = None;
        if !same_room {
            self.switch_history(&chat.id, hit.is_none() && saved.is_none());
        }
        self.current = Some(chat);
        self.timeline = Some(timeline);
        self.clear_selection_state();
        self.history_delay = None;
        self.loading_older = false;
        self.auto_older = false;
        self.loading_history = false;
        self.error = None;
        if let Some(hit) = hit {
            self.return_to = Some(
                saved.map_or(chat_header::ReadingPosition::Latest, |(id, offset)| {
                    chat_header::ReadingPosition::Event(id, offset)
                }),
            );
            self.found = Some(hit.target.clone());
            self.archive = Some(hit);
            self.refresh_history(None, window, cx);
        } else {
            self.refresh_history(saved, window, cx);
        }
        cx.notify();
    }

    fn load_older(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(timeline) = self.timeline.clone() else {
            return;
        };
        if self.loading_older {
            return;
        }
        self.loading_older = true;
        let revision = self.revision;
        self.error = None;
        cx.notify();
        let anchor = self.posts.first().map(|p| p.id.clone());
        let task = cx.background_spawn(async move {
            let result = timeline.load_anchored(true, anchor);
            (timeline, result)
        });
        cx.spawn_in(window, async move |this, cx| {
            let (requested, result) = task.await;
            let _ = this.update_in(cx, |view, window, cx| {
                if view.connection == Some(Connection::Expired)
                    || !view
                        .timeline
                        .as_ref()
                        .is_some_and(|t| Arc::ptr_eq(t, &requested))
                {
                    return;
                }
                view.loading_older = false;
                match result {
                    Ok(_) if revision != view.revision || view.loading_history => {
                        // Read the expanded window again without overwriting newer arrivals.
                        view.revision += 1;
                        view.refresh_history(None, window, cx);
                    }
                    Ok(page) => {
                        view.show(page);
                        view.maybe_fetch_pinned(cx);
                    }
                    Err(error) => view.error = Some(error),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn maybe_fetch_pinned(&mut self, cx: &mut Context<Self>) {
        let loaded_pins = self.posts.iter().filter(|p| p.pinned).count()
            + self
                .pins
                .cached
                .iter()
                .filter(|p| !self.posts.iter().any(|q| q.id == p.id))
                .count();
        let Some(room_id) = self.current.as_ref().map(|c| c.id.clone()) else {
            return;
        };
        let key = (room_id.clone(), self.pins.ids.clone());
        if self.pins.total > loaded_pins as u64
            && let Some(session) = self.session.clone()
            && self.pins.fetched_key.as_ref() != Some(&key)
        {
            self.pins.fetched_key = Some(key);
            self.pins.fetch_gen = self.pins.fetch_gen.wrapping_add(1);
            let generation = self.pins.fetch_gen;
            let expected_session = session.clone();
            let target_room = room_id.clone();
            let expected_ids = self.pins.ids.clone();
            cx.spawn(async move |this, cx| {
                let fetched = cx
                    .background_executor()
                    .spawn(async move { session.fetch_pinned_posts(room_id) })
                    .await;
                match fetched {
                    Ok(element_native::PinnedPosts {
                        mut posts,
                        incomplete,
                    }) => {
                        let _ = this.update(cx, |v, cx| {
                            if v.session
                                .as_ref()
                                .is_some_and(|s| Arc::ptr_eq(s, &expected_session))
                                && v.current.as_ref().is_some_and(|c| c.id == target_room)
                                && v.pins.fetch_gen == generation
                                && v.pins.ids == expected_ids
                            {
                                posts.retain(|p| {
                                    v.pins.ids.iter().any(|id| id == &p.id)
                                        && !v.posts.iter().any(|q| q.id == p.id)
                                });
                                v.pins.cached = posts;
                                cx.notify();
                            }
                        });
                        if incomplete {
                            cx.background_executor()
                                .timer(std::time::Duration::from_secs(5))
                                .await;
                            let _ = this.update(cx, |v, _| {
                                if v.pins.fetch_gen == generation {
                                    v.pins.fetched_key = None;
                                }
                            });
                        }
                    }
                    Err(_) => {
                        cx.background_executor()
                            .timer(std::time::Duration::from_secs(5))
                            .await;
                        let _ = this.update(cx, |v, _| {
                            if v.pins.fetch_gen == generation {
                                v.pins.fetched_key = None;
                            }
                        });
                    }
                }
            })
            .detach();
        }
    }
}

mod account;
mod actions;
#[cfg(target_os = "macos")]
mod app_menu;
mod appearance;
use appearance::tone;
#[cfg(all(target_os = "macos", feature = "desktop-tests", debug_assertions))]
mod call_lab;
mod chat_header;
mod composing;
mod desktop_calls;
mod desktop_notifications;
mod device_panel;
mod drawer;
mod file_picker;
mod format_clipboard;
mod format_link;
mod format_ui;
mod forward_panel;
mod global_search;
mod images;
mod keyboard;
mod management;
mod media_panel;
mod mention_panel;
mod motion;
mod pin_panel;
mod playback;
mod poll_panel;
mod privacy;
mod profiles;
mod reaction_picker;
mod rich_text;
mod room_settings;
mod room_sound;
mod scroll;
mod settings;
mod start;
mod thread_panel;
mod toolbar;
mod updates;
mod view;
mod voice;
mod window_size;

#[cfg(feature = "desktop-tests")]
mod screenshots;

#[cfg(target_os = "macos")]
fn sandbox_smoke() {
    let dir = dirs::data_local_dir().unwrap();
    std::fs::create_dir_all(&dir).unwrap();
    let file = tempfile::NamedTempFile::new_in(dir).unwrap();
    std::fs::write(file.path(), b"test").unwrap();
    assert_eq!(std::fs::read(file.path()).unwrap(), b"test");
    let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let _client = std::net::TcpStream::connect(listener.local_addr().unwrap()).unwrap();
    let entry = keyring::Entry::new(
        "org.federra.sandbox-preview.matrix",
        &uuid::Uuid::new_v4().to_string(),
    )
    .unwrap();
    entry.set_password("test").unwrap();
    let result = entry.get_password();
    entry.delete_credential().unwrap();
    assert_eq!(result.unwrap(), "test");
}

fn main() {
    #[cfg(target_os = "macos")]
    if std::env::args().nth(1).as_deref() == Some("--test-notification") {
        if let Err(error) = desktop_notifications::check_banner() {
            eprintln!("{error}");
            std::process::exit(1);
        }
        return;
    }
    #[cfg(all(target_os = "macos", feature = "desktop-tests", debug_assertions))]
    if std::env::args().nth(1).as_deref() == Some("--matrixrtc-window-test") {
        return federra_macos_calls::lab::start(call_lab::run);
    }
    #[cfg(target_os = "macos")]
    let smoke = std::env::args().nth(1).as_deref() == Some("--sandbox-smoke");
    #[cfg(target_os = "macos")]
    if element_native::SANDBOX_PREVIEW {
        let home = dirs::home_dir().expect("Sandbox home unavailable");
        assert!(
            home.ends_with("Library/Containers/org.federra.sandbox-preview/Data"),
            "Refusing to start outside the preview container"
        );
        if smoke {
            sandbox_smoke();
        }
    } else if smoke {
        std::process::exit(2);
    }
    #[cfg(feature = "desktop-tests")]
    if matches!(
        std::env::args().nth(1).as_deref(),
        Some("--screenshots" | "--performance")
    ) {
        return screenshots::run();
    }
    let preferences = appearance::Appearance::restore();
    if let Some(lang) = &preferences.language {
        element_native::initialize_language(lang.clone());
    }
    let (tx, rx) = tokio::sync::mpsc::channel(16);
    #[cfg(target_os = "windows")]
    if let Some(dir) = dirs::data_local_dir()
        && matches!(
            desktop_notifications::instance::forward(
                &dir.join("ElementNative"),
                tx.clone(),
                std::env::args().nth(1).as_deref()
            ),
            Ok(true)
        )
    {
        return;
    }
    let application = gpui_kit::application().with_assets(gpui_kit::assets::Assets);
    let reopen = tx.clone();
    application.on_reopen(move |_| {
        let _ = reopen.try_send(desktop_notifications::Request::Activate);
    });
    let links = tx.clone();
    application.on_open_urls(move |urls| {
        for url in urls {
            desktop_notifications::link(&links, url)
        }
    });
    for arg in std::env::args().skip(1) {
        desktop_notifications::link(&tx, arg)
    }
    application.run(move |cx| {
        #[cfg(target_os = "windows")]
        cx.set_app_identity(desktop_notifications::APP_ID, "Federra");
        gpui_kit::init(cx);
        #[cfg(target_os = "macos")]
        app_menu::install(cx);
        gpui_kit::component::set_locale(match element_native::desktop_language() {
            "zh-Hans" => "zh-CN",
            language => language,
        });
        if let Some(dir) = dirs::config_dir() {
            cx.set_global(window_size::WindowDirectory(dir.join("ElementNative")));
        }
        let main = window_size::Kind::Main;
        gpui_kit::open_window(main.options(cx), cx, move |window, cx| {
            cx.new(move |cx| {
                main.observe(window, cx);
                let mut view = Messenger::new(window, cx);
                view.start_language = preferences.language.clone();
                view.init_appearance(preferences, window, cx);
                #[cfg(target_os = "macos")]
                if smoke {
                    window.on_next_frame(|_, cx| {
                        println!("Sandbox window ready");
                        cx.quit();
                    });
                    return view;
                }
                view.init_privacy(window, cx);
                view.init_notices(tx, rx, window, cx);
                if !view.privacy.deferred {
                    view.resume(window, cx);
                }
                view
            })
        })
        .detach_and_log_err(cx);
    });
}
