use super::*;
use component::input;

actions!(
    messenger,
    [
        Settings,
        NewChat,
        FindChat,
        FindMessage,
        FindGlobal,
        Minimize,
        Zoom,
        FullScreen,
        Hide,
        HideOthers,
        ShowAll,
        Quit
    ]
);

pub(super) fn install(cx: &mut App) {
    cx.on_action(|_: &Quit, cx| cx.quit());
    cx.on_action(|_: &Hide, cx| cx.hide());
    cx.on_action(|_: &HideOthers, cx| cx.hide_other_apps());
    cx.on_action(|_: &ShowAll, cx| cx.unhide_other_apps());
    cx.bind_keys([
        KeyBinding::new("cmd-q", Quit, None),
        KeyBinding::new("cmd-h", Hide, None),
        KeyBinding::new("cmd-alt-h", HideOthers, None),
        KeyBinding::new("cmd-m", Minimize, None),
        KeyBinding::new("ctrl-cmd-f", FullScreen, None),
        KeyBinding::new("cmd-,", Settings, None),
        KeyBinding::new("cmd-n", NewChat, None),
        KeyBinding::new("cmd-k", FindChat, None),
        KeyBinding::new("cmd-f", FindMessage, None),
        KeyBinding::new("cmd-shift-f", FindGlobal, None),
    ]);
    let formatting = format_ui::menu(cx);
    use MenuItem as Item;
    cx.set_menus([
        Menu::new("Federra").items([
            Item::action(tr::settings(), Settings),
            Item::separator(),
            Item::os_submenu(tr::services(), SystemMenuType::Services),
            Item::separator(),
            Item::action(tr::hide_federra(), Hide),
            Item::action(tr::hide_others(), HideOthers),
            Item::action(tr::show_all(), ShowAll),
            Item::separator(),
            Item::action(tr::quit_federra(), Quit),
        ]),
        Menu::new(tr::chats()).items([
            Item::action(tr::new_chat(), NewChat),
            Item::action(tr::focus_search(), FindChat),
            Item::action(tr::search_everywhere(), FindGlobal),
            Item::action(tr::find_messages(), FindMessage),
        ]),
        Menu::new(tr::edit_menu()).items([
            Item::os_action(tr::undo(), input::Undo, OsAction::Undo),
            Item::os_action(tr::redo(), input::Redo, OsAction::Redo),
            Item::separator(),
            Item::os_action(tr::cut(), input::Cut, OsAction::Cut),
            Item::os_action(tr::copy(), input::Copy, OsAction::Copy),
            Item::os_action(tr::paste(), input::Paste, OsAction::Paste),
            Item::os_action(tr::select_all(), input::SelectAll, OsAction::SelectAll),
        ]),
        formatting,
        Menu::new(tr::view()).items([Item::action(tr::toggle_full_screen(), FullScreen)]),
        Menu::new(tr::window()).items([
            Item::action(tr::minimize(), Minimize),
            Item::action(tr::zoom(), Zoom),
        ]),
    ]);
}

impl Messenger {
    pub(super) fn menu_actions(&self, root: Div, cx: &Context<Self>) -> Div {
        root.on_action(|_: &Minimize, w, _| w.minimize_window())
            .on_action(|_: &Zoom, w, _| w.zoom_window())
            .on_action(|_: &FullScreen, w, _| w.toggle_fullscreen())
            .when(
                self.session.is_some()
                    && self.panel == Panel::Chats
                    && !self.has_modal_overlay()
                    && self.connection != Some(Connection::Expired),
                |d| {
                    d.on_action(cx.listener(|v, _: &Settings, w, cx| {
                        v.open_settings(w, cx);
                    }))
                    .on_action(cx.listener(|v, _: &NewChat, w, cx| v.new_chat(w, cx)))
                    .on_action(cx.listener(|v, _: &FindGlobal, w, cx| v.show_global(w, cx)))
                    .on_action(cx.listener(|v, _: &FindChat, w, cx| v.focus_search(w, cx)))
                    .when(
                        self.current.is_some() && self.thread.is_none(),
                        |d| {
                            d.on_action(
                                cx.listener(|v, _: &FindMessage, w, cx| v.find_messages(w, cx)),
                            )
                        },
                    )
                },
            )
    }
}

#[cfg(all(test, feature = "desktop-tests"))]
mod tests {
    #[test]
    fn installs_the_native_menu_bar() {
        gpui_kit::TestAppContext::single().update(|cx| {
            gpui_kit::init(cx);
            super::install(cx);
            let menus = cx.get_menus().unwrap();
            assert_eq!(menus[3].items.len(), 13);
            assert!(menus.iter().all(|m| !m.items.is_empty()));
            assert_eq!(
                menus.iter().map(|m| m.name.as_ref()).collect::<Vec<&str>>(),
                [
                    "Federra",
                    crate::tr::chats(),
                    crate::tr::edit_menu(),
                    crate::tr::format(),
                    crate::tr::view(),
                    crate::tr::window()
                ]
            );
        });
    }
}
