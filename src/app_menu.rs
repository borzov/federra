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
    use MenuItem as Item;
    cx.set_menus([
        Menu::new("Federra").items([
            Item::action(tr("Настройки…", "Settings…"), Settings),
            Item::separator(),
            Item::os_submenu(tr("Службы", "Services"), SystemMenuType::Services),
            Item::separator(),
            Item::action(tr("Скрыть Federra", "Hide Federra"), Hide),
            Item::action(tr("Скрыть остальные", "Hide Others"), HideOthers),
            Item::action(tr("Показать все", "Show All"), ShowAll),
            Item::separator(),
            Item::action(tr("Завершить Federra", "Quit Federra"), Quit),
        ]),
        Menu::new(tr("Чаты", "Chats")).items([
            Item::action(tr("Новый чат…", "New Chat…"), NewChat),
            Item::action(tr("Поиск чатов", "Find Chats"), FindChat),
            Item::action(tr("Глобальный поиск", "Global Search"), FindGlobal),
            Item::action(tr("Поиск в переписке", "Find Messages"), FindMessage),
        ]),
        Menu::new(tr("Правка", "Edit")).items([
            Item::os_action(tr("Отменить", "Undo"), input::Undo, OsAction::Undo),
            Item::os_action(tr("Повторить", "Redo"), input::Redo, OsAction::Redo),
            Item::separator(),
            Item::os_action(tr("Вырезать", "Cut"), input::Cut, OsAction::Cut),
            Item::os_action(tr("Скопировать", "Copy"), input::Copy, OsAction::Copy),
            Item::os_action(tr("Вставить", "Paste"), input::Paste, OsAction::Paste),
            Item::os_action(
                tr("Выделить всё", "Select All"),
                input::SelectAll,
                OsAction::SelectAll,
            ),
        ]),
        Menu::new(tr("Вид", "View")).items([Item::action(
            tr("Переключить полноэкранный режим", "Toggle Full Screen"),
            FullScreen,
        )]),
        Menu::new(tr("Окно", "Window")).items([
            Item::action(tr("Свернуть", "Minimize"), Minimize),
            Item::action(tr("Изменить масштаб", "Zoom"), Zoom),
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
                    && self.global.is_none()
                    && self.media.is_none()
                    && self.forward.is_none()
                    && self.connection != Some(Connection::Expired),
                |d| {
                    d.on_action(cx.listener(|v, _: &Settings, w, cx| {
                        v.panel = Panel::Account;
                        v.drawer_focus.focus(w, cx);
                        cx.notify();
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
            assert!(menus.iter().all(|m| !m.items.is_empty()));
            assert_eq!(
                menus.iter().map(|m| m.name.as_ref()).collect::<Vec<&str>>(),
                ["Federra", "Чаты", "Правка", "Вид", "Окно"]
            );
        });
    }
}
