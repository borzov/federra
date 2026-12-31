use super::*;
use component::{menu::DropdownMenu, native_menu::NativeMenu};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Command {
    Info,
    Favourite(bool),
    Alerts,
    SetAlert(element_native::Alerts),
    Read,
    MarkRead(bool),
    SetUnread(bool),
    Settings,
    File,
    Sticker,
    Poll,
    Location,
    Voice,
    Media,
    ExportChat(file_picker::ChatExportFormat),
}

#[derive(Clone, Debug, PartialEq, Action)]
#[action(namespace = messenger, no_json)]
pub(super) struct ToolbarAction(String, Command);

pub(super) enum Item {
    Action(&'static str, &'static [u8], Command),
    Submenu(&'static str, Vec<(&'static str, bool, Command)>),
    Separator,
}

pub(super) fn commands(
    button: Button,
    room: String,
    anchor: Anchor,
    items: Vec<Item>,
) -> AnyElement {
    // Test windows have no NSView. Exercise the same commands with the drawn menu.
    if cfg!(all(target_os = "macos", not(test))) {
        return button
            .on_click(move |e, w, cx| {
                let menu = items
                    .iter()
                    .fold(NativeMenu::new(), |menu, item| match item {
                        Item::Action(label, icon, command) => menu.menu_with_icon(
                            *label,
                            component::Icon::default().data(icon),
                            Box::new(ToolbarAction(room.clone(), *command)),
                        ),
                        Item::Submenu(label, entries) => {
                            let sub = entries.iter().fold(
                                NativeMenu::new(),
                                |sub, (title, checked, command)| {
                                    sub.menu_with_check(
                                        *title,
                                        *checked,
                                        Box::new(ToolbarAction(room.clone(), *command)),
                                    )
                                },
                            );
                            menu.submenu(*label, sub)
                        }
                        Item::Separator => menu.separator(),
                    });
                menu.show(e.position(), w, cx);
            })
            .into_any_element();
    }
    button
        .dropdown_menu_with_anchor(anchor, move |menu, _, _| {
            items
                .iter()
                .fold(menu.min_w(px(248.)), |menu, item| match item {
                    Item::Action(label, icon, command) => menu.item(
                        appearance::menu_choice(*label)
                            .icon(component::Icon::default().data(icon))
                            .action(Box::new(ToolbarAction(room.clone(), *command))),
                    ),
                    Item::Submenu(label, entries) => {
                        let fallback = entries.first().map(|(_, _, cmd)| *cmd);
                        match fallback {
                            Some(Command::SetAlert(_)) => menu.item(
                                appearance::menu_choice(*label)
                                    .icon(
                                        component::Icon::default()
                                            .data(include_bytes!("icons/bell.svg")),
                                    )
                                    .action(Box::new(ToolbarAction(room.clone(), Command::Alerts))),
                            ),
                            Some(Command::MarkRead(_)) => menu.item(
                                appearance::menu_choice(*label)
                                    .icon(
                                        component::Icon::default()
                                            .data(include_bytes!("icons/check-check.svg")),
                                    )
                                    .action(Box::new(ToolbarAction(room.clone(), Command::Read))),
                            ),
                            Some(Command::ExportChat(_)) => {
                                entries.iter().fold(menu, |menu, (title, _, command)| {
                                    menu.item(
                                        appearance::menu_choice(format!("{label} ({title})"))
                                            .icon(
                                                component::Icon::default()
                                                    .data(include_bytes!("icons/download.svg")),
                                            )
                                            .action(Box::new(ToolbarAction(
                                                room.clone(),
                                                *command,
                                            ))),
                                    )
                                })
                            }
                            _ => menu,
                        }
                    }
                    Item::Separator => menu.separator(),
                })
        })
        .into_any_element()
}

impl Messenger {
    pub(super) fn toolbar_action(
        &mut self,
        action: &ToolbarAction,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use Command::*;
        let ToolbarAction(id, command) = action;
        if self.privacy.locked
            || self.panel != Panel::Chats
            || self.busy
            || self.inline_recording()
            || self.has_modal_overlay()
            || self.connection == Some(Connection::Expired)
            || self.current.as_ref().is_none_or(|c| &c.id != id)
        {
            return;
        }
        let id = id.clone();
        match *command {
            Info => self.manage(element_native::Manage::Room { id }, String::new(), w, cx),
            Favourite(enabled) => {
                if let Some(s) = self.session.clone() {
                    self.run(
                        w,
                        cx,
                        move || s.set_favourite(id, enabled),
                        |v, _, w, cx| v.refresh(w, cx),
                    );
                }
            }
            Alerts => self.show_alerts = !self.show_alerts,
            SetAlert(mode) => {
                if let Some(s) = self.session.clone() {
                    self.run(
                        w,
                        cx,
                        move || s.set_alerts(id, mode),
                        |v, _, w, cx| {
                            v.show_alerts = false;
                            v.refresh(w, cx);
                        },
                    );
                }
            }
            Read | MarkRead(_) => {
                self.read_target = self
                    .posts
                    .iter()
                    .rfind(|p| p.system.is_none())
                    .map(|p| p.id.clone());
                if let MarkRead(private) = *command
                    && self.read_target.is_some()
                {
                    let visibility = if private {
                        element_native::ReadVisibility::Private
                    } else {
                        element_native::ReadVisibility::Public
                    };
                    self.confirm_read(visibility, w, cx);
                }
            }
            SetUnread(unread) => {
                if let Some(s) = self.session.clone() {
                    self.run(
                        w,
                        cx,
                        move || s.set_unread(id, unread),
                        |v, _, w, cx| v.refresh(w, cx),
                    );
                }
            }
            Settings => self.open_room_settings(id, w, cx),
            File | Sticker => self.pick_file(*command == Sticker, w, cx),
            Poll => self.new_poll(w, cx),
            Location => {
                self.show_media(w, cx);
                if let Some(panel) = &self.media {
                    panel.point.update(cx, |input, cx| input.focus(w, cx));
                }
            }
            Voice => self.record(w, cx),
            Media => self.show_media(w, cx),
            ExportChat(format) => self.export_chat_history(format, w, cx),
        }
        cx.notify();
    }
}
