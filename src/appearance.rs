use super::*;
use component::{Theme, ThemeMode};
use serde::{Deserialize, Serialize};
use std::cell::Cell;

#[derive(Default, Copy, Clone, PartialEq, Serialize, Deserialize)]
enum Mode {
    #[default]
    System,
    Light,
    Dark,
}

#[derive(Default, Copy, Clone, PartialEq, Serialize, Deserialize)]
pub(super) struct Appearance {
    mode: Mode,
    size: SizeChoice,
    #[serde(default)]
    sidebar: SidebarWidth,
}

#[derive(Default, Copy, Clone, PartialEq, Serialize, Deserialize)]
enum SidebarWidth {
    Narrow,
    #[default]
    Automatic,
    Wide,
}

#[derive(Default, Copy, Clone, PartialEq, Serialize, Deserialize)]
enum SizeChoice {
    Small,
    #[default]
    Normal,
    Large,
}

// GPUI uses one application theme, including callbacks that draw outside Render.
thread_local! { static DARK:Cell<bool>=const {Cell::new(false)}; }

pub(super) fn tone(light: u32) -> Rgba {
    rgb(if DARK.get() { dark_color(light) } else { light })
}

fn dark_color(light: u32) -> u32 {
    match light {
        0x1976d2 => 0x285a87,
        0xffffff => 0x202e3d,
        0xdeecf6 | 0xe4eff8 | 0xf1f5fa => 0x101a24,
        0xd5eeff => 0x244e70,
        0xb7dcff => 0x1d527e,
        0xe6ecf2 | 0xe4e9ef | 0xcbdfef => 0x35485d,
        0xeff4f9 | 0xeef5fa | 0xf4f8fc | 0xeff6ff | 0xe7f1fa => 0x2b4056,
        0xe4f0ff | 0xe6f2ff | 0xe3f0ff | 0xeaf4ff | 0xbcdaf1 | 0x174c86 => 0x345576,
        0x172438 | 0x17334b => 0xeff6ff,
        0x718196 | 0x567085 | 0x536980 | 0x8496ab | 0x56728c | 0x6184a0 => 0xb2c6dc,
        0x2484e8 | 0x146fc8 | 0x2479b3 | 0x14689e | 0x205d92 | 0x1265a4 | 0x196fb3 => 0x8dd2ff,
        0xffe6a1 | 0xffefd4 => 0x694d1e,
        0xffede9 => 0x4c2631,
        0xc43749 | 0xa93324 => 0xff95a2,
        _ => light,
    }
}

impl Appearance {
    pub(super) fn sidebar_width(self, window: f32) -> f32 {
        match self.sidebar {
            SidebarWidth::Narrow => 326.,
            SidebarWidth::Automatic => (window * 0.29).clamp(326., 405.),
            SidebarWidth::Wide => (window - 434.).clamp(326., 440.),
        }
    }

    fn path() -> Option<std::path::PathBuf> {
        Some(
            dirs::config_dir()?
                .join("ElementNative")
                .join("appearance.json"),
        )
    }
    fn save(self) -> Result<(), ChatError> {
        let path = Self::path().ok_or(ChatError::Storage)?;
        let dir = path.parent().ok_or(ChatError::Storage)?;
        std::fs::create_dir_all(dir).map_err(|_| ChatError::Storage)?;
        let file = tempfile::NamedTempFile::new_in(dir).map_err(|_| ChatError::Storage)?;
        serde_json::to_writer(&file, &self).map_err(|_| ChatError::Storage)?;
        file.persist(path).map_err(|_| ChatError::Storage)?;
        Ok(())
    }
    pub(super) fn font(self) -> Pixels {
        px(match self.size {
            SizeChoice::Small => 14.,
            SizeChoice::Normal => 16.,
            SizeChoice::Large => 18.,
        })
    }

    #[cfg(feature = "desktop-tests")]
    pub(super) fn preview(&mut self, dark: bool, w: &mut Window, cx: &mut App) {
        self.mode = if dark { Mode::Dark } else { Mode::Light };
        self.apply(w, cx);
    }

    fn apply(self, w: &mut Window, cx: &mut App) {
        let mode = match self.mode {
            Mode::Light => ThemeMode::Light,
            Mode::Dark => ThemeMode::Dark,
            Mode::System => w.appearance().into(),
        };
        DARK.set(mode.is_dark());
        Theme::change(mode, Some(w), cx);
        Theme::update(cx, |theme| {
            theme.font_size = self.font();
            let colors = &mut theme.colors;
            colors.button_primary = rgb(0x1976d2).into();
            colors.button_primary_hover = rgb(0x146fc8).into();
            colors.button_primary_active = rgb(0x125faa).into();
            colors.button_primary_foreground = rgb(0xffffff).into();
        });
        w.refresh();
    }
}

impl Messenger {
    pub(super) fn init_appearance(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.appearance = Appearance::path()
            .and_then(|path| std::fs::read(path).ok())
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        self.appearance.apply(w, cx);
        cx.observe_window_appearance(w, |v, w, cx| {
            if v.appearance.mode == Mode::System {
                v.appearance.apply(w, cx);
            }
        })
        .detach();
    }

    pub(super) fn appearance_panel(&self, cx: &Context<Self>) -> Div {
        let current = self.appearance;
        let option = |id: &'static str, label: &'static str, value: Appearance| {
            Button::new(id)
                .label(label)
                .when(current == value, |b| b.primary())
                .on_click(cx.listener(move |v, _, w, cx| {
                    if v.appearance == value {
                        return;
                    }
                    if let Err(e) = value.save() {
                        v.error = Some(e);
                        cx.notify();
                        return;
                    }
                    v.appearance = value;
                    value.apply(w, cx);
                    v.scroll.remeasure();
                    cx.notify();
                }))
        };
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(drawer::heading(tr("Тема", "Theme")))
            .child(option(
                "theme-system",
                tr("Как в системе", "System"),
                Appearance {
                    mode: Mode::System,
                    ..current
                },
            ))
            .child(option(
                "theme-light",
                tr("Светлая", "Light"),
                Appearance {
                    mode: Mode::Light,
                    ..current
                },
            ))
            .child(option(
                "theme-dark",
                tr("Тёмная", "Dark"),
                Appearance {
                    mode: Mode::Dark,
                    ..current
                },
            ))
            .child(drawer::heading(tr("Размер текста", "Text size")))
            .child(option(
                "font-small",
                tr("Мелкий", "Small"),
                Appearance {
                    size: SizeChoice::Small,
                    ..current
                },
            ))
            .child(option(
                "font-normal",
                tr("Обычный", "Default"),
                Appearance {
                    size: SizeChoice::Normal,
                    ..current
                },
            ))
            .child(option(
                "font-large",
                tr("Крупный", "Large"),
                Appearance {
                    size: SizeChoice::Large,
                    ..current
                },
            ))
            .child(drawer::heading(tr(
                "Ширина списка чатов",
                "Chat list width",
            )))
            .children(
                [
                    (
                        "sidebar-narrow",
                        tr("Узкая", "Narrow"),
                        SidebarWidth::Narrow,
                    ),
                    (
                        "sidebar-auto",
                        tr("Автоматически", "Automatic"),
                        SidebarWidth::Automatic,
                    ),
                    ("sidebar-wide", tr("Широкая", "Wide"), SidebarWidth::Wide),
                ]
                .into_iter()
                .map(|(id, label, sidebar)| option(id, label, Appearance { sidebar, ..current })),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::{Appearance, Mode, SizeChoice, dark_color};
    #[test]
    fn sidebar_width_preserves_legacy_settings_and_room_for_messages() {
        let settings: Appearance =
            serde_json::from_str(r#"{"mode":"Dark","size":"Large"}"#).unwrap();
        assert!(settings.mode == Mode::Dark && settings.size == SizeChoice::Large);
        assert_eq!(settings.sidebar_width(1200.), 348.);
        assert_eq!(settings.sidebar_width(1800.), 405.);
        let wide: Appearance =
            serde_json::from_str(r#"{"mode":"Dark","size":"Large","sidebar":"Wide"}"#).unwrap();
        assert_eq!(wide.sidebar_width(1200.), 440.);
        assert_eq!(wide.sidebar_width(760.), 326.);
    }

    #[test]
    fn appearance_round_trip_and_dark_text_contrast() {
        let settings = Appearance {
            mode: Mode::Dark,
            size: SizeChoice::Large,
            sidebar: super::SidebarWidth::Narrow,
        };
        assert!(
            serde_json::from_slice::<Appearance>(&serde_json::to_vec(&settings).unwrap()).unwrap()
                == settings
        );
        fn luminance(c: u32) -> f64 {
            let linear = |x: u32| {
                let v = (x & 255) as f64 / 255.;
                if v <= 0.04045 {
                    v / 12.92
                } else {
                    ((v + 0.055) / 1.055).powf(2.4)
                }
            };
            0.2126 * linear(c >> 16) + 0.7152 * linear(c >> 8) + 0.0722 * linear(c)
        }
        for (text, bg) in [
            (0x172438, 0xffffff),
            (0xe7f4ff, 0x1976d2),
            (0x718196, 0xffffff),
            (0x172438, 0xd5eeff),
            (0x146fc8, 0xd5eeff),
            (0x172438, 0xb7dcff),
            (0x146fc8, 0xb7dcff),
            (0xa93324, 0xffede9),
        ] {
            assert!(
                (luminance(dark_color(text)) + 0.05) / (luminance(dark_color(bg)) + 0.05) > 4.5
            );
        }
    }
}
