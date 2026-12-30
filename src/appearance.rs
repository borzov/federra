use super::*;
use component::{Theme, ThemeMode};
use gpui_kit::base::Disableable;
use serde::{Deserialize, Serialize};
use std::cell::Cell;

#[derive(Debug, Default, Copy, Clone, PartialEq, Serialize, Deserialize)]
pub(super) enum Readers {
    Inline,
    #[default]
    Below,
    Checks,
    Boundary,
}
#[derive(Default, Copy, Clone, PartialEq, Serialize, Deserialize)]
pub(super) enum Mode {
    #[default]
    System,
    Light,
    Dark,
}

#[derive(Default, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Appearance {
    pub(super) motion: motion::Mode,
    mode: Mode,
    high_contrast: bool,
    pub(super) readers: Readers,
    pub(super) hide_preview: bool,
    pub(super) modified_enter: bool,
    pub(super) format_toolbar: bool,
    pub(super) send_typing: bool,
    pub(super) public_receipts: bool,
    pub(super) language: Option<String>,
    sidebar: SidebarWidth,
    pattern: Pattern,
    background: Palette,
    ink: Palette,
    // Incoming background/text, then outgoing background/text. None follows the theme.
    bubbles: [Option<u32>; 4],
    interface: Typeface,
    messages: Typeface,
}
#[derive(Clone, PartialEq, Serialize, Deserialize)]
struct Typeface {
    family: String,
    points: u8,
}
impl Default for Typeface {
    fn default() -> Self {
        Self {
            family: String::new(),
            points: 13,
        }
    }
}
impl Typeface {
    fn name(&self) -> SharedString {
        if self.family.is_empty() {
            ".SystemUIFont".into()
        } else {
            self.family.clone().into()
        }
    }
}

#[derive(Default, Copy, Clone, PartialEq, Serialize, Deserialize)]
enum SidebarWidth {
    Narrow,
    #[default]
    Automatic,
    Wide,
}

#[derive(Debug, Default, Copy, Clone, PartialEq, Serialize, Deserialize)]
pub(super) enum Pattern {
    Doodles,
    Dots,
    Grid,
    Waves,
    Stars,
    #[default]
    Solid,
}

#[derive(Debug, Default, Copy, Clone, PartialEq, Serialize, Deserialize)]
pub(super) enum Palette {
    Sky,
    Mint,
    Sage,
    Sand,
    Peach,
    Rose,
    Lilac,
    #[default]
    Gray,
}

impl Palette {
    fn color(self, ink: bool) -> Rgba {
        let (light, night, line, dark_line) = match self {
            Self::Sky => (0xdeecf6, 0x101a24, 0xcbdfef, 0x35485d),
            Self::Mint => (0xdbf3ef, 0x102523, 0x98d6ca, 0x30665e),
            Self::Sage => (0xe6f0da, 0x192316, 0xb7d39f, 0x476039),
            Self::Sand => (0xf7eed9, 0x292418, 0xe3c78c, 0x715b32),
            Self::Peach => (0xffe6d9, 0x2d1f17, 0xf2bb98, 0x79492f),
            Self::Rose => (0xfae3eb, 0x2d1823, 0xeba9c0, 0x763852),
            Self::Lilac => (0xeee7fa, 0x231e32, 0xcbb4ea, 0x594675),
            Self::Gray => (0xf6f7fa, 0x17181b, 0xc2c5ca, 0x50535a),
        };
        rgb(match (dark(), ink) {
            (false, false) => light,
            (true, false) => night,
            (false, true) => line,
            (true, true) => dark_line,
        })
    }
}

// GPUI uses one application theme, including callbacks that draw outside Render.
thread_local! {
    static DARK:Cell<bool>=const {Cell::new(false)};
    static CONTRAST:Cell<bool>=const {Cell::new(false)};
    static OPAQUE:Cell<bool>=const {Cell::new(false)};
}

pub(super) fn scrim() -> Rgba {
    if OPAQUE.get() {
        tone(0xf7f7f8)
    } else {
        rgba(0x0b1c3640)
    }
}

fn color(light: u32, night: bool, contrast: bool) -> u32 {
    if contrast {
        match light {
            0x718196 | 0x567085 | 0x536980 | 0x8496ab | 0x56728c | 0x6184a0 | 0x697383
            | 0x62758c => return if night { 0xffffff } else { 0x22262e },
            0xe6ecf2 | 0xe4e9ef => return if night { 0x949ba8 } else { 0x767b84 },
            0x0064ce | 0x1976d2 => return 0x004998,
            _ => {}
        }
    }
    if night {
        return dark_color(light);
    }
    match light {
        0x718196 | 0x567085 | 0x536980 | 0x8496ab | 0x56728c | 0x6184a0 | 0x697383 | 0x62758c => {
            0x535f70
        }
        0x2484e8 | 0x146fc8 | 0x2479b3 | 0x1976d2 => 0x005dbd,
        _ => light,
    }
}

pub(super) fn surface_border() -> Rgba {
    rgba(match (dark(), CONTRAST.get()) {
        (true, true) => 0xffffff38,
        (true, false) => 0xffffff1a,
        (false, true) => 0x0000002c,
        (false, false) => 0x00000014,
    })
}

pub(super) fn subtle_fill() -> Rgba {
    rgba(if dark() { 0xffffff0d } else { 0x00000008 })
}

pub(super) fn media_outline() -> Rgba {
    rgba(if dark() { 0xffffff1a } else { 0x00000014 })
}

pub(super) fn tone(light: u32) -> Rgba {
    rgb(color(light, dark(), CONTRAST.get()))
}

// A light message can be displayed in a dark window.
pub(super) fn light_tone(light: u32) -> Rgba {
    rgb(color(light, false, CONTRAST.get()))
}

fn dark_color(light: u32) -> u32 {
    match light {
        0xf3f1f3 => 0x252930,
        0xe7ebf3 => 0x1e222b,
        0xf7f7f8 => 0x191c22,
        0x18191c => 0xf4f5f6,
        0x697383 => 0xb8bec9,
        0xececf0 => 0x304152,
        0x1976d2 => 0x285a87,
        0xffffff => 0x292a30,
        0xdeecf6 | 0xe4eff8 | 0xf1f5fa | 0xf5f5f7 => 0x101a24,
        0x0064ce => 0x0759b6,
        0x0057ad => 0x0b4fa3,
        0x000000 => 0xffffff,
        0xfff8e6 => 0x44351e,
        0x8a5300 => 0xffdc90,
        0xfff0ee | 0xfff5f4 => 0x49232c,
        0xf5c2bb => 0x7a343d,
        0xf0d58c => 0x6b5324,
        0x1d8a4e => 0x4cd98b,
        0xc27803 => 0xf5b841,
        0xabc7de => 0x4a6078,
        0x62758c => 0xb8bec9,
        0xb7dcff => 0x1d527e,
        0xe6ecf2 | 0xe4e9ef => 0x35485d,
        0xeff4f9 | 0xeef5fa | 0xf4f8fc | 0xeff6ff | 0xe7f1fa => 0x2b4056,
        0xe4f0ff | 0xe6f2ff | 0xe3f0ff | 0xeaf4ff | 0xbcdaf1 | 0x174c86 => 0x345576,
        0x101010 | 0x172438 | 0x17334b => 0xeff6ff,
        0x718196 | 0x567085 | 0x536980 | 0x8496ab | 0x56728c | 0x6184a0 => 0xb2c6dc,
        0x2484e8 | 0x146fc8 | 0x2479b3 | 0x14689e | 0x205d92 | 0x1265a4 | 0x196fb3 => 0x8dd2ff,
        0xffe6a1 | 0xffefd4 => 0x694d1e,
        0xffede9 => 0x4c2631,
        0xc43749 | 0xa93324 => 0xff95a2,
        _ => light,
    }
}

pub(super) fn dark() -> bool {
    DARK.get()
}

pub(super) fn menu_label() -> Div {
    div()
        .font_family(".SystemUIFont")
        .font_weight(FontWeight::NORMAL)
        .text_size(rems(1.))
        .line_height(rems(1.35))
}

pub(super) fn menu_choice(label: impl Into<SharedString>) -> component::menu::PopupMenuItem {
    let label = label.into();
    let text = label.clone();
    component::menu::PopupMenuItem::element(move |_, _| {
        menu_label().min_w_0().truncate().child(text.clone())
    })
    .accessibility_label(label)
}

#[derive(Clone, Debug, PartialEq, Action)]
#[action(namespace = messenger, no_json)]
pub(super) enum Preference {
    Family(bool, String),
    Size(bool, u8),
    Wallpaper(Pattern),
    WallpaperColor(bool, Palette),
    Language(Option<String>),
    Send(bool),
    Receipts(Readers),
    Motion(motion::Mode),
}

fn choice_button(
    button: Button,
    items: impl Fn(&App) -> Vec<(String, bool, Preference)> + 'static,
) -> AnyElement {
    use component::{menu::DropdownMenu, native_menu::NativeMenu};
    if cfg!(all(target_os = "macos", not(test))) {
        return button
            .on_click(move |event, w, cx| {
                let menu = items(cx).into_iter().fold(
                    NativeMenu::new(),
                    |menu, (label, checked, action)| {
                        menu.menu_with_check(label, checked, Box::new(action))
                    },
                );
                menu.show(event.position(), w, cx);
            })
            .into_any_element();
    }
    button
        .dropdown_menu(move |menu, _, cx| {
            items(cx).into_iter().fold(
                menu.scrollable(true).max_h(px(260.)),
                |menu, (label, checked, action)| {
                    menu.item(menu_choice(label).checked(checked).action(Box::new(action)))
                },
            )
        })
        .into_any_element()
}

pub(super) fn languages() -> [(Option<&'static str>, &'static str); 12] {
    [
        (None, tr::system()),
        (Some("ru"), "Русский"),
        (Some("en"), "English"),
        (Some("de"), "Deutsch"),
        (Some("fr"), "Français"),
        (Some("es"), "Español"),
        (Some("pt-BR"), "Português (Brasil)"),
        (Some("it"), "Italiano"),
        (Some("pl"), "Polski"),
        (Some("nl"), "Nederlands"),
        (Some("ja"), "日本語"),
        (Some("zh-Hans"), "简体中文"),
    ]
}

pub(super) fn preference_menu<const N: usize>(
    id: &'static str,
    choices: [(&'static str, Preference); N],
    selected: usize,
) -> AnyElement {
    choice_button(
        Button::new(id)
            .compact()
            .label(format!("{}  ▾", choices[selected].0)),
        move |_| {
            choices
                .iter()
                .enumerate()
                .map(|(i, (label, action))| ((*label).to_owned(), i == selected, action.clone()))
                .collect()
        },
    )
}

fn appearance_row() -> Div {
    drawer::form_row().min_h(px(34.)).py_0()
}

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

fn rgb24(c: Rgba) -> u32 {
    let channel = |x: f32| (x * 255.).round() as u32;
    channel(c.r) << 16 | channel(c.g) << 8 | channel(c.b)
}

pub(super) fn dark_fill(bg: Rgba) -> bool {
    luminance(rgb24(bg)) < 0.179
}

impl Appearance {
    pub(super) fn bubble_colors(&self, mine: bool) -> (Rgba, Rgba) {
        let i = usize::from(mine) * 2;
        let bg = self.bubbles[i]
            .map(rgb)
            .unwrap_or_else(|| tone(if mine { 0x0064ce } else { 0xffffff }));
        let text = self.bubbles[i + 1].map(rgb).unwrap_or_else(|| {
            if dark_fill(bg) {
                rgb(0xffffff)
            } else {
                rgb(0x101010)
            }
        });
        (bg, text)
    }

    pub(super) fn wallpaper(&self, size: Size<Pixels>) -> Div {
        let background = div()
            .absolute()
            .inset_0()
            .overflow_hidden()
            .bg(self.background.color(false));
        let data: &'static [u8] = match self.pattern {
            Pattern::Doodles => include_bytes!("icons/wallpaper.svg"),
            Pattern::Dots => include_bytes!("icons/wallpaper-dots.svg"),
            Pattern::Grid => include_bytes!("icons/wallpaper-grid.svg"),
            Pattern::Waves => include_bytes!("icons/wallpaper-waves.svg"),
            Pattern::Stars => include_bytes!("icons/wallpaper-stars.svg"),
            Pattern::Solid => return background,
        };
        let cols = (f32::from(size.width) / 372.).ceil() as usize;
        let rows = (f32::from(size.height) / 252.).ceil() as usize;
        background.children((0..rows).map(|_| {
            div().flex().flex_none().children((0..cols).map(|_| {
                svg()
                    .data(data)
                    .w(px(372.))
                    .h(px(252.))
                    .flex_none()
                    .text_color(self.ink.color(true))
            }))
        }))
    }

    pub(super) fn sidebar_width(&self, window: f32) -> f32 {
        match self.sidebar {
            SidebarWidth::Narrow => 326.,
            SidebarWidth::Automatic => (window * 0.29).clamp(326., 405.),
            SidebarWidth::Wide => (window - 434.).clamp(326., 440.),
        }
    }

    fn load(bytes: &[u8]) -> Option<Self> {
        #[derive(Deserialize)]
        struct Stored {
            size: Option<String>,
            #[serde(flatten)]
            appearance: Appearance,
        }
        let Stored {
            size,
            mut appearance,
        } = serde_json::from_slice(bytes).ok()?;
        // Earlier versions stored a single scale for both areas.
        if let Some(size) = size {
            let points = match size.as_str() {
                "Small" => 12,
                "Large" => 17,
                _ => 13,
            };
            appearance.interface.points = points;
            appearance.messages.points = points;
        }
        appearance.interface.points = appearance.interface.points.clamp(12, 17);
        appearance.messages.points = appearance.messages.points.clamp(11, 24);
        if !languages()
            .iter()
            .any(|(code, _)| *code == appearance.language.as_deref())
        {
            appearance.language = None;
        }
        Some(appearance)
    }
    fn typeface(&self, messages: bool) -> &Typeface {
        if messages {
            &self.messages
        } else {
            &self.interface
        }
    }
    fn typeface_mut(&mut self, messages: bool) -> &mut Typeface {
        if messages {
            &mut self.messages
        } else {
            &mut self.interface
        }
    }
    pub(super) fn restore() -> Self {
        Self::path()
            .and_then(|path| std::fs::read(path).ok())
            .and_then(|bytes| Self::load(&bytes))
            .unwrap_or_default()
    }

    pub(super) fn sends(&self, event: &InputEvent) -> bool {
        matches!(event,InputEvent::PressEnter{shift:false,secondary} if *secondary || !self.modified_enter)
    }

    fn path() -> Option<std::path::PathBuf> {
        Some(
            dirs::config_dir()?
                .join("ElementNative")
                .join("appearance.json"),
        )
    }
    fn save(&self) -> Result<(), ChatError> {
        let path = Self::path().ok_or(ChatError::Storage)?;
        let dir = path.parent().ok_or(ChatError::Storage)?;
        std::fs::create_dir_all(dir).map_err(|_| ChatError::Storage)?;
        let file = tempfile::NamedTempFile::new_in(dir).map_err(|_| ChatError::Storage)?;
        serde_json::to_writer(&file, self).map_err(|_| ChatError::Storage)?;
        file.persist(path).map_err(|_| ChatError::Storage)?;
        Ok(())
    }
    pub(super) fn font(&self) -> Pixels {
        px(f32::from(self.interface.points))
    }
    pub(super) fn message_size(&self) -> Pixels {
        px(f32::from(self.messages.points))
    }
    pub(super) fn message_caption(&self) -> Pixels {
        (self.message_size() - px(2.)).clamp(px(10.), px(14.))
    }
    pub(super) fn message_style(&self, d: Div) -> Div {
        let size = self.message_size();
        d.font_family(self.messages.name())
            .text_size(size)
            .line_height((size * 1.22).round())
    }

    #[cfg(feature = "desktop-tests")]
    pub(super) fn preview(&mut self, dark: bool, w: &mut Window, cx: &mut App) {
        self.mode = if dark { Mode::Dark } else { Mode::Light };
        self.apply(w, cx);
    }

    pub(super) fn display_options(&self) {
        let contrast = self.high_contrast;
        #[cfg(target_os = "macos")]
        {
            let workspace = objc2_app_kit::NSWorkspace::sharedWorkspace();
            CONTRAST.set(contrast || workspace.accessibilityDisplayShouldIncreaseContrast());
            OPAQUE.set(workspace.accessibilityDisplayShouldReduceTransparency());
        }
        #[cfg(not(target_os = "macos"))]
        CONTRAST.set(contrast);
    }

    pub(super) fn follows_system(&self) -> bool {
        self.mode == Mode::System
    }

    pub(super) fn apply(&self, w: &mut Window, cx: &mut App) {
        self.display_options();
        let mode = match self.mode {
            Mode::Light => ThemeMode::Light,
            Mode::Dark => ThemeMode::Dark,
            Mode::System => w.appearance().into(),
        };
        DARK.set(mode.is_dark());
        Theme::change(mode, Some(w), cx);
        Theme::update(cx, |theme| {
            theme.font_size = self.font();
            theme.font_family = self.interface.name();
            let colors = &mut theme.colors;
            colors.popover_foreground = tone(0x18191c).into();
            colors.popover = tone(0xf7f7f8).into();
            colors.button_primary = tone(0x0064ce).into();
            colors.button_primary_hover = rgb(if dark() {
                0x1671d8
            } else if CONTRAST.get() {
                0x003d80
            } else {
                0x146fc8
            })
            .into();
            colors.button_primary_active = rgb(if dark() {
                0x0d5bb5
            } else if CONTRAST.get() {
                0x003166
            } else {
                0x125faa
            })
            .into();
            colors.button_primary_foreground = rgb(0xffffff).into();
        });
        w.refresh();
    }
}

impl Messenger {
    pub(super) fn init_appearance(
        &mut self,
        settings: Appearance,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.appearance = settings;
        self.apply_enter_mode(cx);
        if !self.appearance.interface.family.is_empty()
            || !self.appearance.messages.family.is_empty()
        {
            let names = cx.text_system().all_font_names();
            for style in [
                &mut self.appearance.interface,
                &mut self.appearance.messages,
            ] {
                if !names.contains(&style.family) {
                    style.family.clear();
                }
            }
        }
        self.appearance.apply(w, cx);
        cx.observe_window_appearance(w, |v, w, cx| {
            if v.appearance.mode == Mode::System {
                v.appearance.apply(w, cx);
            }
        })
        .detach();
    }

    pub(super) fn change_appearance(
        &mut self,
        value: Appearance,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.appearance == value {
            return;
        }
        #[cfg(feature = "desktop-tests")]
        let persist = !self.preview;
        #[cfg(not(feature = "desktop-tests"))]
        let persist = true;
        if persist && let Err(e) = value.save() {
            self.error = Some(e);
            cx.notify();
            return;
        }
        value.apply(w, cx);
        self.appearance = value;
        if self.in_settings {
            cx.emit(settings::Change::Appearance(self.appearance.clone()));
        }
        self.scroll.remeasure();
        cx.notify();
    }

    pub(super) fn pick_preference(
        &mut self,
        action: &Preference,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.privacy.locked
            || self.group_editing()
            || !matches!(
                self.panel,
                Panel::Appearance | Panel::General | Panel::Account
            )
        {
            return;
        }
        let mut value = self.appearance.clone();
        match action.clone() {
            Preference::Family(m, family) => value.typeface_mut(m).family = family,
            Preference::Size(m, points) => value.typeface_mut(m).points = points,
            Preference::Wallpaper(pattern) => value.pattern = pattern,
            Preference::WallpaperColor(ink, color) => {
                if ink {
                    value.ink = color;
                } else {
                    value.background = color;
                }
            }
            Preference::Language(lang) => value.language = lang,
            Preference::Send(modified) => value.modified_enter = modified,
            Preference::Receipts(style) => value.readers = style,
            Preference::Motion(mode) => value.motion = mode,
        }
        self.change_appearance(value, w, cx);
    }

    fn font_row(&self, messages: bool) -> Div {
        let style = self.appearance.typeface(messages);
        let family = style.family.clone();
        let points = style.points;
        let label = if messages {
            tr::messages()
        } else {
            tr::interface()
        };
        let system = tr::system();
        let caption = if family.is_empty() {
            system.to_owned()
        } else {
            family.clone()
        };
        let id = if messages {
            "message-font"
        } else {
            "font-choice"
        };
        let family_button = Button::new((id, 0usize))
            .compact()
            .w(px(167.))
            .overflow_hidden()
            .accessibility_label(format!("{label} · {caption}"))
            .tooltip(caption.clone())
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .w(px(144.))
                    .child(div().truncate().min_w_0().flex_1().child(caption))
                    .child(
                        svg()
                            .data(include_bytes!("icons/chevron-down.svg"))
                            .size(px(13.))
                            .text_color(tone(0x536980))
                            .flex_none(),
                    ),
            );
        let family_button = choice_button(family_button, move |cx| {
            std::iter::once(String::new())
                .chain(
                    cx.text_system()
                        .all_font_names()
                        .into_iter()
                        .filter(|n| !n.is_empty() && !n.starts_with('.')),
                )
                .map(|name| {
                    let title = if name.is_empty() {
                        system.to_owned()
                    } else {
                        name.clone()
                    };
                    (title, name == family, Preference::Family(messages, name))
                })
                .collect()
        });
        let sizes = if messages { 11..=24 } else { 12..=17 };
        let size_button = Button::new((id, 1usize))
            .compact()
            .w(px(78.))
            .accessibility_label(format!("{label} · {points} pt"))
            .label(format!("{points} pt ▾"));
        let size_button = choice_button(size_button, move |_| {
            sizes
                .clone()
                .map(|n| {
                    (
                        format!("{n} pt"),
                        points == n,
                        Preference::Size(messages, n),
                    )
                })
                .collect()
        });
        appearance_row().flex_wrap().child(label).child(
            div()
                .id(id)
                .test_support()
                .flex()
                .items_center()
                .gap_2()
                .child(family_button)
                .child(size_button),
        )
    }

    fn wallpaper_controls(&self, cx: &Context<Self>) -> Div {
        use component::menu::{DropdownMenu, PopupMenuItem};
        let patterns = [
            (Pattern::Doodles, tr::doodles()),
            (Pattern::Dots, tr::dots()),
            (Pattern::Grid, tr::grid()),
            (Pattern::Waves, tr::waves()),
            (Pattern::Stars, tr::stars()),
            (Pattern::Solid, tr::solid()),
        ];
        let current = self.appearance.pattern;
        let palette = |ink: bool| {
            let (id, label, selected) = if ink {
                ("wallpaper-ink", tr::pattern_color(), self.appearance.ink)
            } else {
                (
                    "wallpaper-bg",
                    tr::background_color(),
                    self.appearance.background,
                )
            };
            let colors = [
                (Palette::Sky, tr::sky()),
                (Palette::Mint, tr::mint()),
                (Palette::Sage, tr::sage()),
                (Palette::Sand, tr::sand()),
                (Palette::Peach, tr::peach()),
                (Palette::Rose, tr::rose()),
                (Palette::Lilac, tr::lilac()),
                (Palette::Gray, tr::gray()),
            ];
            let owner = cx.weak_entity();
            let swatch = move |color: Palette, name: &'static str| {
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .size(px(15.))
                            .rounded_full()
                            .bg(color.color(ink))
                            .border_1()
                            .border_color(tone(0xe4e9ef)),
                    )
                    .child(name)
            };
            let name = colors
                .iter()
                .find(|(color, _)| *color == selected)
                .unwrap()
                .1;
            let trigger = Button::new(id)
                .compact()
                .accessibility_label(format!("{label} · {name}"))
                .child(swatch(selected, name).child("▾"));
            let control: AnyElement = if cfg!(all(target_os = "macos", not(test))) {
                trigger
                    .on_click(move |event, w, cx| {
                        let menu = colors.into_iter().fold(
                            component::native_menu::NativeMenu::new(),
                            |menu, (color, name)| {
                                menu.menu_with_check(
                                    name,
                                    selected == color,
                                    Box::new(Preference::WallpaperColor(ink, color)),
                                )
                            },
                        );
                        menu.show(event.position(), w, cx);
                    })
                    .into_any_element()
            } else {
                trigger
                    .dropdown_menu(move |mut menu, _, _| {
                        for (i, (color, name)) in colors.into_iter().enumerate() {
                            let owner = owner.clone();
                            menu = menu.item(
                                PopupMenuItem::element(move |_, _| {
                                    swatch(color, name).id((id, i)).test_support()
                                })
                                .accessibility_label(name)
                                .checked(selected == color)
                                .on_click(move |_, w, cx| {
                                    let _ = owner.update(cx, |v, cx| {
                                        let mut value = v.appearance.clone();
                                        if ink {
                                            value.ink = color;
                                        } else {
                                            value.background = color;
                                        }
                                        v.change_appearance(value, w, cx);
                                    });
                                }),
                            );
                        }
                        menu
                    })
                    .into_any_element()
            };
            appearance_row().child(label).child(control)
        };
        drawer::form_group()
            .child(appearance_row().child(tr::pattern()).child(preference_menu(
                "wallpaper-pattern",
                patterns.map(|(p, name)| (name, Preference::Wallpaper(p))),
                patterns.iter().position(|(p, _)| *p == current).unwrap(),
            )))
            .child(drawer::separator())
            .child(palette(false))
            .when(current != Pattern::Solid, |d| {
                d.child(drawer::separator()).child(palette(true))
            })
    }

    fn bubble_controls(&self, w: &mut Window, cx: &mut Context<Self>) -> Div {
        use component::color_picker::{ColorPicker, ColorPickerEvent, ColorPickerState};
        let mut group = drawer::form_group();
        for (i, label) in [(0, tr::incoming_messages()), (2, tr::my_messages())] {
            let (bg, fg) = self.appearance.bubble_colors(i == 2);
            let a = luminance(rgb24(bg)) + 0.05;
            let b = luminance(rgb24(fg)) + 0.05;
            let hint = if a.max(b) / a.min(b) < 4.5 {
                tr::low_text_contrast()
            } else {
                ""
            };
            let mut row = drawer::form_row().child(drawer::form_label(label, hint));
            for (key, caption, color) in [
                (i, tr::background_color(), bg),
                (i + 1, tr::text_color(), fg),
            ] {
                let owner = cx.weak_entity();
                let state = w.use_keyed_state(
                    ("bubble-color", key),
                    cx,
                    |w, cx: &mut Context<ColorPickerState>| {
                        cx.subscribe_in(
                            &cx.entity(),
                            w,
                            move |_, _, event: &ColorPickerEvent, w, cx| {
                                let ColorPickerEvent::Change(value) = event;
                                let _ = owner.update(cx, |v, cx| {
                                    let mut prefs = v.appearance.clone();
                                    prefs.bubbles[key] = value.map(|h| rgb24(h.to_rgb()));
                                    v.change_appearance(prefs, w, cx);
                                });
                            },
                        )
                        .detach();
                        ColorPickerState::new(w, cx).default_value(color)
                    },
                );
                if !state.read(cx).is_open()
                    && state.read(cx).value().map(|h| rgb24(h.to_rgb())) != Some(rgb24(color))
                {
                    state.update(cx, |v, cx| v.set_value(color, w, cx));
                }
                row = row.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .text_sm()
                        .child(if key == i {
                            tr::background_color()
                        } else {
                            tr::text()
                        })
                        .child(
                            div().id(("color-control", key)).test_support().child(
                                ColorPicker::new(&state)
                                    .accessibility_label(format!("{label} · {caption}"))
                                    .featured_colors(
                                        [
                                            0xffffff, 0x101010, 0x0064ce, 0xedffd9, 0x15522f,
                                            0xfce6ea, 0x202c38,
                                        ]
                                        .map(|c| rgb(c).into())
                                        .to_vec(),
                                    ),
                            ),
                        ),
                );
            }
            if i > 0 {
                group = group.child(drawer::separator())
            }
            group = group.child(row);
        }
        group
    }

    fn theme_picker(&self, cx: &Context<Self>) -> Div {
        let themes = [
            (Mode::System, tr::system_mode()),
            (Mode::Light, tr::light()),
            (Mode::Dark, tr::dark()),
        ];
        drawer::form_group().child(
            div()
                .id("theme-choice")
                .test_support()
                .flex()
                .gap_3()
                .py_2()
                .children(themes.into_iter().enumerate().map(|(i, (mode, name))| {
                    let selected = mode == self.appearance.mode;
                    let dark = mode == Mode::Dark;
                    let pane = if dark { 0x292a30 } else { 0xffffff };
                    let sidebar = if mode == Mode::Light {
                        0xe8ecf3
                    } else {
                        0x1e222b
                    };
                    let sample = div()
                        .w(px(60.))
                        .h(px(37.))
                        .rounded(px(6.))
                        .overflow_hidden()
                        .flex()
                        .shadow_sm()
                        .bg(rgb(pane))
                        .child(div().w(px(20.)).bg(rgb(sidebar)))
                        .child(
                            div()
                                .flex_1()
                                .flex()
                                .flex_col()
                                .justify_center()
                                .gap_1()
                                .p_1()
                                .child(div().w(px(24.)).h(px(8.)).rounded_full().bg(rgb(if dark {
                                    0x54565e
                                } else {
                                    0xdde1e7
                                })))
                                .child(
                                    div()
                                        .self_end()
                                        .w(px(19.))
                                        .h(px(8.))
                                        .rounded_full()
                                        .bg(rgb(0x2989ee)),
                                ),
                        );
                    div()
                        .id(("theme-option", i))
                        .test_support()
                        .tab_index(0)
                        .role(Role::Button)
                        .aria_label(name)
                        .aria_selected(selected)
                        .cursor_pointer()
                        .flex_1()
                        .min_w_0()
                        .max_w(px(116.))
                        .rounded(px(12.))
                        .focus_visible(|d| d.bg(appearance::media_outline()))
                        .child(
                            div()
                                .p(px(2.))
                                .rounded(px(14.))
                                .border_2()
                                .border_color(if selected { tone(0x2484e8) } else { rgba(0) })
                                .child(
                                    div()
                                        .flex()
                                        .justify_center()
                                        .items_center()
                                        .h(px(55.))
                                        .rounded(px(10.))
                                        .bg(linear_gradient(
                                            135.,
                                            linear_color_stop(rgb(0x21c1fc), 0.),
                                            linear_color_stop(rgb(0x0449b5), 1.),
                                        ))
                                        .hover(|d| d.opacity(0.85))
                                        .child(sample),
                                ),
                        )
                        .child(
                            div()
                                .truncate()
                                .text_center()
                                .text_sm()
                                .when(selected, |d| d.font_weight(FontWeight::SEMIBOLD))
                                .child(name),
                        )
                        .on_click(cx.listener(move |v, _, w, cx| {
                            v.change_appearance(
                                Appearance {
                                    mode,
                                    ..v.appearance.clone()
                                },
                                w,
                                cx,
                            )
                        }))
                })),
        )
    }

    pub(super) fn appearance_panel(&self, w: &mut Window, cx: &mut Context<Self>) -> Div {
        let current = &self.appearance;
        let contrast = tr::increase_contrast();
        let colors = self.bubble_controls(w, cx);
        use component::tab::{Tab, TabBar};
        let group =
            |id: &'static str, title: &'static str, choices: [(&'static str, Appearance); 3]| {
                let selected = choices
                    .iter()
                    .position(|(_, value)| value == current)
                    .unwrap();
                appearance_row().flex_wrap().child(title).child(
                    div().id(id).test_support().child(
                        TabBar::new((id, 0usize))
                            .segmented()
                            .children(choices.iter().map(|&(label, _)| {
                                Tab::new()
                                    .label(label)
                                    .min_w(px(68.))
                                    .px_2()
                                    .text_size(rems(12. / 13.))
                            }))
                            .selected_index(selected)
                            .on_click(cx.listener(move |v, index: &usize, w, cx| {
                                v.change_appearance(choices[*index].1.clone(), w, cx);
                            })),
                    ),
                )
            };
        let default_fonts =
            current.interface == Typeface::default() && current.messages == Typeface::default();
        div()
            .flex()
            .flex_col()
            .child(drawer::heading(tr::theme()).pt_0())
            .child(self.theme_picker(cx))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(drawer::heading(tr::messages()).py_0())
                    .child(
                        Button::new("reset-colors")
                            .compact()
                            .ghost()
                            .disabled(current.bubbles == [None; 4])
                            .label(tr::reset_colors())
                            .on_click(cx.listener(|v, _, w, cx| {
                                let mut prefs = v.appearance.clone();
                                prefs.bubbles = [None; 4];
                                v.change_appearance(prefs, w, cx);
                            })),
                    ),
            )
            .child(
                self.message_preview(cx)
                    .rounded(px(12.))
                    .border_1()
                    .border_color(appearance::surface_border())
                    .py(px(4.)),
            )
            .child(colors.mt(px(6.)))
            .child(
                drawer::form_group()
                    .mt(px(6.))
                    .child(
                        appearance_row()
                            .flex_wrap()
                            .child(tr::group_read_receipts())
                            .child(preference_menu(
                                "reader-style",
                                [
                                    (tr::beside_time(), Preference::Receipts(Readers::Inline)),
                                    (tr::below_message(), Preference::Receipts(Readers::Below)),
                                    (tr::checks_only(), Preference::Receipts(Readers::Checks)),
                                    (
                                        tr::reading_position(),
                                        Preference::Receipts(Readers::Boundary),
                                    ),
                                ],
                                self.appearance.readers as usize,
                            )),
                    )
                    .child(drawer::separator())
                    .child(group(
                        "width-choice",
                        tr::chat_list_width(),
                        [
                            (tr::narrow(), SidebarWidth::Narrow),
                            (tr::auto(), SidebarWidth::Automatic),
                            (tr::wide(), SidebarWidth::Wide),
                        ]
                        .map(|(label, sidebar)| {
                            (
                                label,
                                Appearance {
                                    sidebar,
                                    ..current.clone()
                                },
                            )
                        }),
                    )),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .mt(px(2.))
                    .mb(px(2.))
                    .child(drawer::heading(tr::text()).py_0())
                    .child(
                        Button::new("reset-fonts")
                            .ghost()
                            .compact()
                            .disabled(default_fonts)
                            .label(tr::reset_fonts())
                            .on_click(cx.listener(|v, _, w, cx| {
                                v.change_appearance(
                                    Appearance {
                                        interface: Typeface::default(),
                                        messages: Typeface::default(),
                                        ..v.appearance.clone()
                                    },
                                    w,
                                    cx,
                                )
                            })),
                    ),
            )
            .child(
                drawer::form_group()
                    .child(self.font_row(false))
                    .child(drawer::separator())
                    .child(self.font_row(true)),
            )
            .child(drawer::heading(tr::chat_wallpaper()).pt(px(8.)))
            .child(self.wallpaper_controls(cx))
            .child(
                drawer::form_group()
                    .mt(px(10.))
                    .child(
                        appearance_row().child(contrast).child(
                            component::switch::Switch::new("high-contrast")
                                .color(rgb(0x087aff))
                                .accessibility_label(contrast)
                                .checked(current.high_contrast)
                                .on_change(cx.listener(|v, on: &bool, w, cx| {
                                    let mut value = v.appearance.clone();
                                    value.high_contrast = *on;
                                    v.change_appearance(value, w, cx);
                                })),
                        ),
                    )
                    .child(drawer::separator())
                    .child(appearance_row().child(tr::interface_animations()).child(
                        preference_menu(
                            "motion-mode",
                            [
                                (tr::follow_system(), Preference::Motion(motion::Mode::Soft)),
                                (tr::off(), Preference::Motion(motion::Mode::Off)),
                                (
                                    tr::expressive(),
                                    Preference::Motion(motion::Mode::Expressive),
                                ),
                            ],
                            self.appearance.motion as usize,
                        ),
                    )),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::{Appearance, Mode, Typeface, dark_color};

    #[cfg(feature = "desktop-tests")]
    #[test]
    fn color_picker_updates_only_its_bubble_and_survives_theme_changes() {
        use super::component::color_picker::{ColorPickerEvent, ColorPickerState};
        use super::{Messenger, Panel};
        use gpui_kit::{TestAppContext, test::TestWindowExt};

        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let pickers = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let states = pickers.clone();
        let _watch = app.update(|cx| {
            cx.observe_new::<ColorPickerState>(move |_, _, cx| {
                states.borrow_mut().push(cx.entity());
            })
        });
        let (view, cx) = app.add_window_view(|w, cx| {
            let mut v = Messenger::new(w, cx);
            v.in_settings = true;
            v.preview = true;
            v.panel = Panel::Appearance;
            v.appearance = Appearance::default();
            v
        });
        cx.simulate_resize(gpui_kit::size(gpui_kit::px(952.), gpui_kit::px(676.)));
        cx.update(|w, cx| {
            w.render_frame(cx);
            w.click(("color-control", 2usize), cx);
            w.render_frame(cx);
        });
        cx.update(|_, cx| {
            let states = pickers.borrow();
            assert_eq!(states.len(), 4);
            assert!(states[2].read(cx).is_open());
            states[2].update(cx, |v, cx| {
                v.set_open(false, cx);
                cx.emit(ColorPickerEvent::Change(Some(
                    gpui_kit::rgb(0xedffd9).into(),
                )));
            });
        });
        cx.update(|w, cx| {
            w.render_frame(cx);
            w.click(("theme-option", 2usize), cx);
            w.render_frame(cx);
        });
        cx.update(|_, cx| {
            let prefs = &view.read(cx).appearance;
            assert!(prefs.mode == Mode::Dark);
            assert_eq!(super::light_tone(0x14689e), super::rgb(0x14689e));
            assert_eq!(prefs.bubbles, [None, None, Some(0xedffd9), None]);
        });
    }

    #[cfg(feature = "desktop-tests")]
    #[test]
    fn wallpaper_palette_opens_on_demand() {
        use super::{Messenger, Panel};
        use gpui_kit::{TestAppContext, test::TestWindowExt};

        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let (_view, cx) = app.add_window_view(|w, cx| {
            let mut v = Messenger::new(w, cx);
            v.in_settings = true;
            v.preview = true;
            v.panel = Panel::Appearance;
            v.appearance.pattern = super::Pattern::Doodles;
            v
        });
        cx.simulate_resize(gpui_kit::size(gpui_kit::px(816.), gpui_kit::px(566.)));
        cx.update(|w, cx| {
            w.render_frame(cx);
            w.scroll(
                "info-panel",
                gpui_kit::ScrollDelta::Pixels(gpui_kit::point(
                    gpui_kit::px(0.),
                    gpui_kit::px(-460.),
                )),
                cx,
            );
            w.render_frame(cx);
            assert!(
                w.find("wallpaper-ink").bounds().bottom() <= w.find("info-panel").bounds().bottom(),
                "{:?} {:?}",
                w.find("wallpaper-ink").bounds(),
                w.find("info-panel").bounds()
            );
            assert!(w.try_find(("wallpaper-bg", 0usize)).is_none());
            w.click("wallpaper-bg", cx);
            w.render_frame(cx);
            assert!(w.try_find(("wallpaper-bg", 7usize)).is_some());
            assert!(w.try_find(("wallpaper-ink", 0usize)).is_none());
        });
    }

    #[test]
    fn sidebar_width_preserves_legacy_settings_and_room_for_messages() {
        let settings: Appearance = Appearance::load(br#"{"mode":"Dark","size":"Large"}"#).unwrap();
        assert!(
            settings.mode == Mode::Dark
                && settings.interface.points == 17
                && settings.messages.points == 17
        );
        assert_eq!(settings.sidebar_width(1200.), 348.);
        assert_eq!(settings.sidebar_width(1800.), 405.);
        assert!(settings.readers == super::Readers::Below);
        assert!(settings.motion == crate::motion::Mode::Soft);
        let wide: Appearance =
            Appearance::load(br#"{"mode":"Dark","size":"Large","sidebar":"Wide"}"#).unwrap();
        assert_eq!(wide.sidebar_width(1200.), 440.);
        assert_eq!(wide.sidebar_width(760.), 326.);
    }

    #[test]
    fn language_choices_survive_restart_and_unknown_codes_use_system() {
        let mut choices: Vec<_> = super::languages()
            .into_iter()
            .filter_map(|(code, _)| code)
            .collect();
        choices.sort_unstable();
        assert_eq!(choices, crate::tr::LANGUAGES);
        for (code, _) in super::languages() {
            let settings = Appearance {
                language: code.map(str::to_owned),
                ..Default::default()
            };
            let restored = Appearance::load(&serde_json::to_vec(&settings).unwrap()).unwrap();
            assert_eq!(restored.language, settings.language);
        }
        let restored = Appearance::load(br#"{"language":"unknown","mode":"Dark"}"#).unwrap();
        assert_eq!(restored.language, None);
        assert!(restored.mode == Mode::Dark);
    }

    #[test]
    fn bubble_colors_are_independent_and_old_preferences_still_load() {
        let mut settings = Appearance::load(br#"{"language":"ru"}"#).unwrap();
        assert_eq!(settings.bubbles, [None; 4]);
        settings.bubbles = [
            Some(0xffcc88),
            Some(0x39290b),
            Some(0x144098),
            Some(0xeeeeff),
        ];
        let saved = Appearance::load(&serde_json::to_vec(&settings).unwrap()).unwrap();
        assert_eq!(
            saved.bubble_colors(false),
            (super::rgb(0xffcc88), super::rgb(0x39290b))
        );
        assert_eq!(
            saved.bubble_colors(true),
            (super::rgb(0x144098), super::rgb(0xeeeeff))
        );
        settings.bubbles = [Some(0x101010), None, Some(0xfafafa), None];
        assert_eq!(settings.bubble_colors(false).1, super::rgb(0xffffff));
        assert_eq!(settings.bubble_colors(true).1, super::rgb(0x101010));
    }

    #[test]
    fn appearance_round_trip_and_dark_text_contrast() {
        let settings = Appearance {
            high_contrast: true,
            motion: crate::motion::Mode::Expressive,
            readers: super::Readers::Boundary,
            format_toolbar: true,
            send_typing: true,
            public_receipts: true,
            hide_preview: true,
            modified_enter: true,
            language: Some("ru".into()),
            mode: Mode::Dark,
            interface: Typeface {
                family: "Georgia".into(),
                points: 15,
            },
            messages: Typeface {
                family: "Menlo".into(),
                points: 18,
            },
            sidebar: super::SidebarWidth::Narrow,
            pattern: super::Pattern::Waves,
            background: super::Palette::Lilac,
            ink: super::Palette::Mint,
            bubbles: [None; 4],
        };
        assert!(
            serde_json::from_slice::<Appearance>(&serde_json::to_vec(&settings).unwrap()).unwrap()
                == settings
        );
        use super::luminance;
        assert!(Appearance::default().pattern == super::Pattern::Solid);
        for night in [false, true] {
            for contrast in [false, true] {
                let rgb = |c| super::color(c, night, contrast);
                for (text, bg) in [
                    (0xffffff, 0x0064ce),
                    (0xe7f4ff, 0x1976d2),
                    (0x718196, 0xffffff),
                    (0x2479b3, 0xffffff),
                    (0xa93324, 0xfff0ee),
                    (0x8a5300, 0xfff8e6),
                ] {
                    let a = luminance(if text == 0xffffff { text } else { rgb(text) }) + 0.05;
                    let b = luminance(rgb(bg)) + 0.05;
                    assert!(a.max(b) / a.min(b) >= 4.5, "{text:x} on {bg:x}");
                }
            }
        }
        for (text, bg) in [
            (0x172438, 0xffffff),
            (0xe7f4ff, 0x1976d2),
            (0x718196, 0xffffff),
            (0x101010, 0xb7dcff),
            (0x146fc8, 0xb7dcff),
            (0x146fc8, 0xe6f2ff),
            (0xa93324, 0xffede9),
            (0xa93324, 0xfff5f4),
            (0x18191c, 0xfff5f4),
            (0x1d8a4e, 0xffffff),
            (0xc27803, 0xffffff),
        ] {
            assert!(
                (luminance(dark_color(text)) + 0.05) / (luminance(dark_color(bg)) + 0.05) > 4.5,
                "{text:x} on {bg:x}"
            );
        }
    }

    #[test]
    fn font_preferences_are_independent_and_bounded() {
        let mut a = Appearance::default();
        assert_eq!(a.font(), gpui_kit::px(13.));
        assert_eq!(a.message_size(), a.font());
        a.typeface_mut(true).points = 20;
        a.typeface_mut(false).family = "Georgia".into();
        let b = Appearance::load(&serde_json::to_vec(&a).unwrap()).unwrap();
        assert!(b == a);
        assert!(b.messages.family.is_empty());
        assert_eq!(b.interface.points, 13);
        a.interface.points = 0;
        a.messages.points = 255;
        let b = Appearance::load(&serde_json::to_vec(&a).unwrap()).unwrap();
        assert_eq!((b.interface.points, b.messages.points), (12, 24));
    }
}
