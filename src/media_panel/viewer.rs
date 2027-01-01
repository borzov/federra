use super::*;
use gpui_kit::base::Disableable;

impl Messenger {
    fn photos<'a>(&'a self, panel: &'a Panel) -> Vec<&'a Post> {
        let items = if panel.gallery {
            &panel.items
        } else if let Some(thread) = &self.thread {
            &thread.posts
        } else {
            &self.posts
        };
        items
            .iter()
            .filter(|p| matches!(p.media, Some(MediaKind::Photo | MediaKind::Sticker)))
            .collect()
    }

    pub(crate) fn step_photo(&mut self, next: bool, w: &mut Window, cx: &mut Context<Self>) {
        let Some(p) = &self.media else { return };
        let Some((id, _)) = &p.image else { return };
        let photos = self.photos(p);
        let Some(index) = photos.iter().position(|post| &post.id == id) else {
            return;
        };
        let Some(i) = index.checked_add_signed(if next { 1 } else { -1 }) else {
            return;
        };
        if let Some(post) = photos.get(i)
            && let Some(kind) = post.media
        {
            self.open_media(post.id.clone(), kind, w, cx);
        }
    }

    pub(crate) fn toggle_photo_fullscreen(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(panel) = &mut self.media
            && panel.image.is_some()
        {
            panel.entered_fullscreen = !w.is_fullscreen();
            w.toggle_fullscreen();
            cx.notify();
        }
    }

    pub(crate) fn leave_viewer(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(p) = &mut self.media else { return };
        if p.recording.is_some() {
            self.player = None;
        }
        self.error = None;
        if p.entered_fullscreen && w.is_fullscreen() {
            w.toggle_fullscreen();
        }
        p.entered_fullscreen = false;
        let return_to_gallery =
            (p.upload.take().is_some() || p.image.take().is_some()) && p.gallery;
        if !return_to_gallery {
            self.media = None;
            if self.panel == crate::Panel::Manage {
                self.focus.focus(w, cx);
            } else if self.current.is_some() {
                self.composer().update(cx, |field, cx| field.focus(w, cx));
            }
        } else {
            self.focus.focus(w, cx);
        }
        cx.notify();
    }

    pub(super) fn photo_view(
        &self,
        p: &Panel,
        id: &str,
        image: Arc<Image>,
        fullscreen: bool,
        lights: bool,
        cx: &Context<Self>,
    ) -> Div {
        let photos = self.photos(p);
        let index = photos.iter().position(|post| post.id == id);
        let post = index.map(|i| photos[i]);
        let name = post
            .and_then(|post| post.filename.clone())
            .unwrap_or_else(|| "photo.png".into());
        let target = id.to_owned();
        let title = post
            .map(|post| format!("{}  ·  {}", self.sender_name(&post.sender), name))
            .unwrap_or_else(|| name.clone());
        let zoom_label = if p.zoomed {
            tr::fit()
        } else {
            tr::double_zoom()
        };
        let screen_label = if fullscreen {
            tr::exit_full_screen()
        } else {
            tr::full_screen()
        };
        let counter = index
            .map(|i| format!("{} / {}", i + 1, photos.len()))
            .unwrap_or_default();
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .bg(rgb(0x101822))
            .text_color(rgb(0xf6faff))
            .child(
                view::window_header(lights)
                    .id("photo-header")
                    .test_support()
                    .bg(rgb(0x1b2838))
                    .child(div().flex_1().min_w_0().truncate().child(title))
                    .child(div().flex_none().min_w(px(44.)).text_right().child(counter))
                    .child(
                        Button::new(if p.zoomed { "zoom-reset" } else { "zoom-in" })
                            .compact()
                            .label(if p.zoomed { "1×" } else { "2×" })
                            .accessibility_label(zoom_label)
                            .tooltip(zoom_label)
                            .on_click(cx.listener(|v, _, _, cx| {
                                if let Some(panel) = &mut v.media {
                                    panel.zoomed = !panel.zoomed;
                                    cx.notify();
                                }
                            })),
                    )
                    .child(
                        Button::new("save-photo")
                            .compact()
                            .icon(
                                component::Icon::default()
                                    .data(include_bytes!("../icons/download.svg")),
                            )
                            .accessibility_label(tr::save_as())
                            .tooltip(tr::save_as())
                            .on_click(cx.listener(move |v, _, w, cx| {
                                v.export_file(target.clone(), &name, w, cx)
                            })),
                    )
                    .child(
                        Button::new("fullscreen-photo")
                            .compact()
                            .icon(
                                component::Icon::default()
                                    .data(include_bytes!("../icons/fullscreen.svg")),
                            )
                            .accessibility_label(screen_label)
                            .tooltip(screen_label)
                            .on_click(cx.listener(|v, _, w, cx| v.toggle_photo_fullscreen(w, cx))),
                    )
                    .child(
                        Button::new("close-media")
                            .compact()
                            .icon(component::Icon::default().data(include_bytes!("../icons/x.svg")))
                            .accessibility_label(tr::close())
                            .tooltip(tr::close())
                            .on_click(cx.listener(|v, _, w, cx| {
                                if !v.busy {
                                    v.leave_viewer(w, cx)
                                }
                            })),
                    ),
            )
            .children(self.cancel_download(cx))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .items_center()
                    .px_3()
                    .gap_2()
                    .child(
                        Button::new("previous-photo")
                            .icon(
                                component::Icon::default()
                                    .data(include_bytes!("../icons/arrow-left.svg")),
                            )
                            .accessibility_label(tr::previous_photo())
                            .disabled(!index.is_some_and(|i| i > 0))
                            .on_click(cx.listener(|v, _, w, cx| v.step_photo(false, w, cx))),
                    )
                    .child(
                        div()
                            .id(("photo-frame", usize::from(p.zoomed)))
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .min_h_0()
                            .map(|frame| {
                                if p.zoomed {
                                    frame.overflow_scroll()
                                } else {
                                    frame.overflow_hidden()
                                }
                            })
                            .child(
                                // Keep the image's intrinsic ratio out of the scroll layout.
                                div()
                                    .id("photo-canvas")
                                    .test_support()
                                    .relative()
                                    .size(relative(if p.zoomed { 2. } else { 1. }))
                                    .flex_none()
                                    .child(
                                        img(image)
                                            .absolute()
                                            .inset_0()
                                            .size_full()
                                            .max_h_full()
                                            .max_w_full()
                                            .object_fit(ObjectFit::Contain),
                                    ),
                            ),
                    )
                    .child(
                        Button::new("next-photo")
                            .icon(
                                component::Icon::default()
                                    .data(include_bytes!("../icons/arrow-right.svg")),
                            )
                            .accessibility_label(tr::next_photo())
                            .disabled(!index.is_some_and(|i| i + 1 < photos.len()))
                            .on_click(cx.listener(|v, _, w, cx| v.step_photo(true, w, cx))),
                    ),
            )
            .when_some(
                post.filter(|post| post.filename.as_ref() != Some(&post.body)),
                |d, post| {
                    d.child(
                        div()
                            .id("photo-caption")
                            .max_h(px(100.))
                            .overflow_y_scroll()
                            .px_4()
                            .py_2()
                            .child(post.body.clone()),
                    )
                },
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .gap_3()
                    .p_3()
                    .when(photos.len() > 1, |d| {
                        d.child(div().flex().items_center().gap(px(5.)).children(
                            photos.iter().enumerate().take(12).map(|(i, photo)| {
                                let active = index == Some(i);
                                let target = photo.id.clone();
                                div()
                                    .id(("photo-dot", i))
                                    .cursor_pointer()
                                    .h(px(6.))
                                    .w(px(if active { 18. } else { 6. }))
                                    .rounded_full()
                                    .bg(rgba(if active { 0xffffffff } else { 0xffffff55 }))
                                    .on_click(cx.listener(move |v, _, w, cx| {
                                        if !active && !v.busy {
                                            v.open_media(target.clone(), MediaKind::Photo, w, cx);
                                        }
                                    }))
                            }),
                        ))
                    })
                    .child(
                        Button::new("return-gallery")
                            .compact()
                            .label(tr::back_to_gallery())
                            .on_click(cx.listener(|v, _, w, cx| {
                                if v.busy {
                                    return;
                                }
                                let gallery = v.media.as_ref().is_some_and(|p| p.gallery);
                                v.leave_viewer(w, cx);
                                if !gallery {
                                    v.show_media(w, cx);
                                }
                            })),
                    ),
            )
    }
}

#[cfg(all(test, feature = "desktop-tests"))]
mod tests {
    use super::{Image, ImageFormat, MediaKind, Messenger, TestAppContext};
    use crate::scroll::tests::page;
    use gpui_kit::test::TestWindowExt;

    #[test]
    fn photos_follow_display_order_skip_files_and_escape_preserves_draft() {
        for (iw, ih) in [(512, 512), (1600, 320), (320, 1200)] {
            let mut app = TestAppContext::single();
            app.update(gpui_kit::init);
            let (view, cx) = app.add_window_view(|w, cx| {
                let mut view = Messenger::new(w, cx);
                view.draft
                    .update(cx, |field, cx| field.set_value("draft", w, cx));
                let mut history = page(0..4, false);
                for (p, k) in history.posts.iter_mut().zip([
                    MediaKind::Photo,
                    MediaKind::Voice,
                    MediaKind::Document,
                    MediaKind::Sticker,
                ]) {
                    p.media = Some(k);
                    p.filename = Some(format!("file-{}", p.id));
                }
                view.show(history);
                let mut panel = Messenger::media_panel(w, cx);
                let ids = |p: &super::Panel| {
                    view.photos(p)
                        .iter()
                        .map(|post| post.id.clone())
                        .collect::<Vec<_>>()
                };
                assert_eq!(ids(&panel), ["$0", "$3"]);
                panel.gallery = true;
                panel.items = view.posts.iter().rev().cloned().collect();
                assert_eq!(ids(&panel), ["$3", "$0"]);
                let mut bytes = std::io::Cursor::new(Vec::new());
                image::DynamicImage::new_rgb8(iw, ih)
                    .write_to(&mut bytes, image::ImageFormat::Png)
                    .unwrap();
                panel.image = Some((
                    "$3".into(),
                    std::sync::Arc::new(Image::from_bytes(ImageFormat::Png, bytes.into_inner())),
                ));
                view.media = Some(panel);
                view
            });
            for (width, height) in [(1040., 740.), (420., 480.)] {
                cx.simulate_resize(gpui_kit::size(gpui_kit::px(width), gpui_kit::px(height)));
                cx.update(|w, cx| {
                    w.render_frame(cx);
                    let header = w.find("photo-header").bounds();
                    assert_eq!(header.top(), gpui_kit::px(0.));
                    assert_eq!(header.size.height, gpui_kit::px(54.));
                    assert!(w.try_find("save-photo").is_some());
                    assert!(w.find("close-media").bounds().right() <= w.viewport_size().width);
                    let frame = w.find("photo-canvas").bounds();
                    assert!(frame.top() >= w.find("close-media").bounds().bottom());
                    assert!(frame.bottom() <= w.find("return-gallery").bounds().top());
                    assert!(frame.size.width > gpui_kit::px(200.));
                    w.click("zoom-in", cx);
                    w.render_frame(cx);
                    assert!(w.try_find("zoom-reset").is_some());
                    let enlarged = w.find("photo-canvas").bounds();
                    assert_eq!(enlarged.size.width, frame.size.width * 2.);
                    assert_eq!(enlarged.size.height, frame.size.height * 2.);
                    w.click("zoom-reset", cx);
                    w.render_frame(cx);
                    assert!(w.try_find("zoom-reset").is_none());
                });
            }
            cx.update(|w, cx| {
                w.press("escape", cx);
                assert!(view.read(cx).media.as_ref().unwrap().image.is_none());
                assert!(w.try_find("clear-media").is_some());
                w.press("escape", cx);
                assert!(view.read(cx).media.is_none());
                assert_eq!(view.read(cx).draft.read(cx).value().as_ref(), "draft");
            });
        }
    }
}
