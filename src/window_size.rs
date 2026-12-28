use super::*;
use std::path::PathBuf;

pub(super) struct WindowDirectory(pub PathBuf);
impl Global for WindowDirectory {}

#[derive(Clone, Copy)]
pub(super) enum Kind {
    Main,
    Settings,
}

impl Kind {
    fn path(self, cx: &App) -> Option<PathBuf> {
        Some(cx.try_global::<WindowDirectory>()?.0.join(match self {
            Self::Main => "main-window.json",
            Self::Settings => "settings-window.json",
        }))
    }

    pub(super) fn options(self, cx: &App) -> WindowOptions {
        let saved = self
            .path(cx)
            .and_then(|path| std::fs::read(path).ok())
            .and_then(|bytes| serde_json::from_slice::<Size<Pixels>>(&bytes).ok())
            .filter(|s| s.width > px(0.) && s.height > px(0.));
        let (desired, minimum) = match self {
            Self::Main => {
                let min = size(px(420.), px(480.));
                (saved.map(|s| s.max(&min)), Some(min))
            }
            Self::Settings => {
                let min = size(px(640.), px(440.));
                (
                    Some(saved.unwrap_or(size(px(952.), px(676.))).max(&min)),
                    Some(min),
                )
            }
        };
        let bounds = desired.map(|s| {
            let mut bounds = Bounds::centered(None, s, cx);
            // AppKit expands a content rect with fractional edges to whole points.
            bounds.origin.x = bounds.origin.x.round();
            bounds.origin.y = bounds.origin.y.round();
            bounds
        });
        #[cfg(not(target_os = "macos"))]
        let options = WindowOptions::default();
        #[cfg(target_os = "macos")]
        let options = {
            let mut custom = component::TitleBar::window_options();
            if let Some(titlebar) = custom.titlebar.as_mut() {
                let left = match self {
                    Self::Main => 15.,
                    Self::Settings => 22.,
                };
                titlebar.traffic_light_position = Some(point(px(left), px(20.)));
            }
            custom
        };
        WindowOptions {
            window_bounds: bounds.map(WindowBounds::Windowed),
            window_min_size: minimum.map(|min| bounds.map_or(min, |b| min.min(&b.size))),
            ..options
        }
    }

    pub(super) fn observe(self, w: &mut Window, cx: &mut Context<Messenger>) {
        let Some(path) = self.path(cx) else { return };
        // Persist the visible viewport, including the integrated toolbar on macOS.
        let initial = w.viewport_size();
        let mut state = WindowSize {
            path,
            initial,
            latest: initial,
        };
        cx.observe_window_bounds(w, move |_, w, _| state.record(w))
            .detach();
    }
}

struct WindowSize {
    path: PathBuf,
    initial: Size<Pixels>,
    latest: Size<Pixels>,
}

impl WindowSize {
    fn record(&mut self, w: &Window) {
        let size = w.viewport_size();
        if w.is_visible()
            && !w.is_maximized()
            && !w.is_fullscreen()
            && !w.is_simple_fullscreen()
            && size.width > px(0.)
            && size.height > px(0.)
        {
            self.latest = size;
        }
    }

    fn save(&self) -> std::io::Result<()> {
        let dir = self.path.parent().unwrap();
        std::fs::create_dir_all(dir)?;
        let file = tempfile::NamedTempFile::new_in(dir)?;
        serde_json::to_writer(&file, &self.latest)?;
        file.persist(&self.path)?;
        Ok(())
    }
}

// GPUI drops the window's bounds observer both on close and on application quit.
impl Drop for WindowSize {
    fn drop(&mut self) {
        if self.latest != self.initial
            && let Err(error) = self.save()
        {
            eprintln!("Failed to save window size: {error}");
        }
    }
}

#[cfg(all(test, feature = "desktop-tests"))]
mod tests {
    use super::{Kind, Messenger, WindowDirectory};
    use gpui_kit::{TestAppContext, WindowVisibility, px, size};

    #[test]
    fn main_size_survives_quit_and_fits_visible_display() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = TestAppContext::single();
        app.update(|cx| {
            gpui_kit::init(cx);
            cx.set_global(WindowDirectory(dir.path().into()));
        });
        let (_, cx) = app.add_window_view(|w, cx| {
            Kind::Main.observe(w, cx);
            Messenger::new(w, cx)
        });
        cx.simulate_resize(size(px(900.), px(600.)));
        cx.simulate_resize(size(px(4000.), px(780.)));
        assert_eq!(dir.path().read_dir().unwrap().count(), 0);
        app.quit();

        app.new_app().update(|cx| {
            cx.set_global(WindowDirectory(dir.path().into()));
            let main = Kind::Main.options(cx);
            #[cfg(target_os = "macos")]
            {
                let bar = main.titlebar.unwrap();
                assert!(bar.appears_transparent && main.app_owns_titlebar_drag);
                assert_eq!(
                    bar.traffic_light_position,
                    Some(gpui_kit::point(px(15.), px(20.)))
                );
            }
            let saved = main.window_bounds.unwrap().get_bounds();
            let visible = cx.primary_display().unwrap().visible_bounds();
            assert_eq!(saved.size, size(visible.size.width, px(780.)));
        });
    }

    #[test]
    fn settings_reopen_with_last_visible_size() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = TestAppContext::single();
        app.update(|cx| {
            gpui_kit::init(cx);
            cx.set_global(WindowDirectory(dir.path().into()));
        });
        let (view, cx) = app.add_window_view(|w, cx| {
            let mut view = Messenger::new(w, cx);
            view.preview = true;
            view
        });
        let app = cx.cx.clone();
        let mut open = || {
            cx.update(|w, cx| view.update(cx, |v, cx| v.open_settings(w, cx)));
            cx.run_until_parked();
            cx.update(|_, cx| view.read(cx).settings_window.unwrap())
        };
        let settings = open();
        app.update(|cx| {
            let options = Kind::Settings.options(cx);
            assert_eq!(
                options.window_bounds.unwrap().get_bounds().size,
                size(px(952.), px(676.))
            );
            #[cfg(target_os = "macos")]
            {
                let bar = options.titlebar.unwrap();
                assert!(bar.appears_transparent && options.app_owns_titlebar_drag);
                assert!(bar.traffic_light_position.is_some());
            }
        });
        let expected = size(px(887.), px(589.));
        app.simulate_window_resize(settings, expected);
        app.simulate_window_visibility_change(settings, WindowVisibility::Hidden);
        app.simulate_window_resize(settings, size(px(712.), px(500.)));
        app.update(|cx| settings.update(cx, |_, w, _| w.remove_window()).unwrap());
        let reopened = open();
        app.update(|cx| {
            let bounds = Kind::Settings
                .options(cx)
                .window_bounds
                .unwrap()
                .get_bounds();
            assert_eq!(bounds.origin.x, bounds.origin.x.round());
            assert_eq!(bounds.origin.y, bounds.origin.y.round());
            assert_eq!(
                reopened.update(cx, |_, w, _| w.viewport_size()).unwrap(),
                expected
            );
            assert!(Kind::Main.options(cx).window_bounds.is_none());
        });
    }
}
