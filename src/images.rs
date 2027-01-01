//! Only request visible Matrix thumbnails. Keep decoded pixels scoped to the session.
use super::*;
use element_native::MediaKind;
use std::time::{Duration, Instant};

#[derive(Clone, PartialEq, Eq, Hash)]
enum Key {
    Avatar(Option<String>),
    Profile(String),
    Member(String, String),
    Attachment(String, String),
}

#[derive(Default)]
pub(super) struct Images {
    pub(super) profile_names: HashMap<String, String>,
    ready: HashMap<Key, (Instant, Option<Arc<RenderImage>>)>,
    pending: HashMap<Key, Task<()>>,
}

impl Images {
    #[cfg(target_os = "macos")]
    pub(super) fn call_avatar(&self, room: &str) -> Option<String> {
        use ::image::{ExtendedColorType, ImageEncoder, codecs::png::PngEncoder};
        let image = self.cached(&Key::Avatar(Some(room.to_owned())))?.as_ref()?;
        let size = image.size(0);
        let mut pixels = image.as_bytes(0)?.to_vec();
        // GPUI caches BGRA, while PNG expects RGBA.
        for pixel in pixels.as_chunks_mut::<4>().0 {
            pixel.swap(0, 2);
        }
        let mut png = Vec::new();
        PngEncoder::new(&mut png)
            .write_image(
                &pixels,
                size.width.0 as u32,
                size.height.0 as u32,
                ExtendedColorType::Rgba8,
            )
            .ok()?;
        let mut data = ruma::serde::Base64::<ruma::serde::base64::Standard>::new(png).encode();
        while !data.len().is_multiple_of(4) {
            data.push('=');
        }
        Some(data)
    }

    #[cfg(feature = "desktop-tests")]
    pub(super) fn preview(&mut self, rooms: &[Chat], cx: &mut App) {
        let mut photo = |key, name: &str| {
            let bytes = std::fs::read(format!("prototype/img/{name}.jpg")).unwrap();
            let image = Image::from_bytes(
                ImageFormat::Png,
                element_native::display_photo(&bytes).unwrap(),
            )
            .to_image_data(cx.svg_renderer())
            .unwrap();
            self.insert(key, Some(image), cx);
        };
        for (chat, name) in rooms
            .iter()
            .zip(["peak", "44", "camp", "12", "pine", "32", "lake", "33", "28"])
        {
            photo(Key::Avatar(Some(chat.id.clone())), name);
        }
        let room = &rooms[0].id;
        photo(Key::Member(room.clone(), "@anna:example.org".into()), "44");
        photo(Key::Attachment(room.clone(), "$2".into()), "lake");
        photo(Key::Attachment(room.clone(), "$4".into()), "peak");
    }

    pub(super) fn clear(&mut self, cx: &mut App) {
        self.pending.clear();
        self.profile_names.clear();
        for (_, (_, image)) in self.ready.drain() {
            if let Some(image) = image {
                cx.drop_image(image, None);
            }
        }
    }

    fn remove(&mut self, key: &Key, cx: &mut App) {
        if let Some((_, Some(image))) = self.ready.remove(key) {
            cx.drop_image(image, None);
        }
    }

    pub(super) fn clear_avatar(&mut self, room: Option<String>, cx: &mut App) {
        let key = Key::Avatar(room);
        self.remove(&key, cx);
        self.pending.remove(&key);
    }

    fn insert(&mut self, key: Key, image: Option<Arc<RenderImage>>, cx: &mut App) {
        self.remove(&key, cx);
        // Attachments can be 320×320 pixels, portraits at most 128×128.
        let attachment = matches!(key, Key::Attachment(..));
        let limit = if attachment { 32 } else { 96 };
        if self.ready.len() >= limit {
            let peers = self
                .ready
                .iter()
                .filter(|(k, _)| matches!(k, Key::Attachment(..)) == attachment);
            if peers.clone().count() >= limit
                && let Some((oldest, _)) = peers.min_by_key(|(_, (time, _))| *time)
            {
                self.remove(&oldest.clone(), cx);
            }
        }
        self.ready.insert(key, (Instant::now(), image));
    }

    fn finish(&mut self, key: Key, result: Result<Arc<RenderImage>, ChatError>, cx: &mut App) {
        if matches!(result, Err(ChatError::Network))
            && !matches!(key, Key::Attachment(..))
            && let Some((time, Some(_))) = self.ready.get_mut(&key)
        {
            *time = Instant::now();
            return;
        }
        self.insert(key, result.ok(), cx);
    }

    fn cached(&self, key: &Key) -> Option<&Option<Arc<RenderImage>>> {
        // Keep the previous portrait while its current Matrix URL is checked.
        match key {
            Key::Attachment(..) => self.fresh(key),
            _ => self.ready.get(key).map(|(_, image)| image),
        }
    }

    fn fresh(&self, key: &Key) -> Option<&Option<Arc<RenderImage>>> {
        let (time, image) = self.ready.get(key)?;
        let ttl = if image.is_none() { 30 } else { 300 };
        (time.elapsed() < Duration::from_secs(ttl)).then_some(image)
    }
}

impl Messenger {
    fn load_image(&mut self, key: Key, cx: &mut Context<Self>) {
        let Some(session) = (match &key {
            Key::Profile(slot) => self.desktop.background_profile(slot),
            _ => self.session.clone(),
        }) else {
            return;
        };
        if self.images.pending.len() >= 3
            || self.images.pending.contains_key(&key)
            || self.images.fresh(&key).is_some()
            || self.connection == Some(Connection::Expired)
        {
            return;
        }
        let renderer = cx.svg_renderer();
        let request = key.clone();
        let task = cx.background_spawn(async move {
            let mut profile_name = None;
            let bytes = match request {
                Key::Avatar(None) | Key::Profile(_) => {
                    session.profile_thumbnail().and_then(|(name, data)| {
                        profile_name = Some(name.filter(|s| !s.trim().is_empty()));
                        data.ok_or(ChatError::Attachment)
                    })
                }
                Key::Member(room, user) => session.member_thumbnail(&room, &user),
                Key::Avatar(room) => session.avatar_thumbnail(room.as_deref()),
                Key::Attachment(room, event) => session.inline_thumbnail(&room, &event),
            };
            let image = bytes.and_then(|data| {
                Image::from_bytes(ImageFormat::Png, data)
                    .to_image_data(renderer)
                    .map_err(|_| ChatError::Attachment)
            });
            (profile_name, image)
        });
        self.images.pending.insert(
            key.clone(),
            cx.spawn(async move |this, cx| {
                let (name, image) = task.await;
                let _ = this.update(cx, |v, cx| {
                    v.images.pending.remove(&key);
                    if let Some(name) = name {
                        if let Key::Profile(slot) = &key {
                            v.images.profile_names.remove(slot);
                            if let Some(name) = name {
                                v.images.profile_names.insert(slot.clone(), name);
                            }
                        } else {
                            v.settings_name = name;
                        }
                    }
                    v.images.finish(key, image, cx);
                    cx.notify();
                });
            }),
        );
    }

    pub(super) fn space_avatar(
        &self,
        id: &str,
        size: f32,
        fallback: Div,
        cx: &Context<Self>,
    ) -> Div {
        self.image_slot(
            div().size(px(size)).flex_none(),
            Key::Avatar(Some(id.to_owned())),
            fallback,
            cx,
        )
    }

    fn image_slot(
        &self,
        slot: Div,
        key: Key,
        fallback: impl IntoElement,
        cx: &Context<Self>,
    ) -> Div {
        let avatar = !matches!(key, Key::Attachment(..));
        let slot = match self.images.cached(&key) {
            Some(Some(image)) => slot.child(
                img(image.clone())
                    .size_full()
                    .object_fit(if avatar {
                        ObjectFit::Cover
                    } else {
                        ObjectFit::Contain
                    })
                    .when(avatar, |d| d.rounded_full()),
            ),
            _ => slot.child(fallback),
        };
        if self.images.fresh(&key).is_some()
            || self.session.is_none()
            || self.images.pending.len() >= 3
            || self.images.pending.contains_key(&key)
        {
            return slot;
        }
        let view = cx.weak_entity();
        slot.relative().child(
            canvas(
                |_, _, _| (),
                move |bounds, _, w, cx| {
                    if bounds.intersects(&w.content_mask().bounds) {
                        cx.defer(move |cx| {
                            let _ = view.update(cx, |v, cx| v.load_image(key, cx));
                        });
                    }
                },
            )
            .absolute()
            .inset_0()
            .size_full(),
        )
    }

    pub(super) fn inline_media(&self, post: &Post, cx: &Context<Self>) -> Option<impl IntoElement> {
        self.inline_media_on(post, appearance::dark(), None, cx)
    }
    pub(super) fn inline_media_on(
        &self,
        post: &Post,
        blue: bool,
        window: Option<&mut Window>,
        cx: &Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let kind = post.media?;
        let target = post.id.clone();
        if matches!(
            kind,
            MediaKind::Document | MediaKind::Voice | MediaKind::Audio
        ) {
            let (icon, title, action) = match kind {
                MediaKind::Voice => {
                    let (icon, action) = self.voice_action(&target);
                    (icon, tr::voice_message(), action)
                }
                MediaKind::Audio => (
                    include_bytes!("icons/music.svg").as_slice(),
                    tr::audio_recording(),
                    tr::play(),
                ),
                _ => (
                    include_bytes!("icons/download.svg").as_slice(),
                    tr::document(),
                    tr::save_as(),
                ),
            };
            let name = post.filename.clone().unwrap_or_else(|| title.into());
            let caption = if kind == MediaKind::Voice {
                title.to_owned()
            } else {
                name.clone()
            };
            let (stem, ext) = if kind == MediaKind::Voice {
                (caption.clone(), None)
            } else if let Some((base, suffix)) = caption.rsplit_once('.')
                && !base.is_empty()
                && !suffix.is_empty()
                && suffix.chars().count() <= 24
                && !suffix.chars().any(char::is_whitespace)
            {
                (base.to_owned(), Some(suffix.to_owned()))
            } else {
                (caption.clone(), None)
            };
            let format_bytes = |bytes: u64| {
                if bytes >= 1024 * 1024 {
                    format!("{:.1} MB", bytes as f64 / (1024. * 1024.))
                } else if bytes >= 1024 {
                    format!("{:.1} KB", bytes as f64 / 1024.)
                } else {
                    format!("{bytes} B")
                }
            };
            let mut meta_parts: Vec<String> = Vec::new();
            if let Some(ms) = post.duration_ms {
                meta_parts.push(format!("{}:{:02}", ms / 60000, ms / 1000 % 60));
            }
            if let Some(bytes) = post.file_size {
                meta_parts.push(format_bytes(bytes));
            }
            if kind == MediaKind::Document
                && let Some(suffix) = &ext
            {
                meta_parts.push(suffix.to_uppercase());
            }
            let meta = meta_parts.join(" · ");
            let detail_aria = if meta.is_empty() {
                action.to_owned()
            } else {
                format!("{meta} · {action}")
            };
            let icon_bg = if blue {
                rgba(0x001b4438)
            } else {
                appearance::light_tone(0x0064ce)
            };
            let hover_bg = if blue {
                rgba(0xffffff1c)
            } else {
                rgba(0x2989e514)
            };
            let focus_bg = if blue {
                rgba(0xffffff28)
            } else {
                rgba(0x2989e524)
            };
            return Some(
                div()
                    .id(format!("file-{target}"))
                    .test_support()
                    .role(Role::Button)
                    .aria_label(format!("{caption} · {detail_aria}"))
                    .tab_index(0)
                    .cursor_pointer()
                    .flex()
                    .gap(px(10.))
                    .items_center()
                    .px(px(2.))
                    .py(px(2.))
                    .rounded_lg()
                    .min_w(px(210.))
                    .max_w(px(360.))
                    .hover(move |d| d.bg(hover_bg))
                    .focus_visible(move |d| d.bg(focus_bg))
                    .child(
                        div()
                            .size(px(42.))
                            .rounded_full()
                            .bg(icon_bg)
                            .flex_none()
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(svg().data(icon).size(px(20.)).text_color(rgb(0xffffff))),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .child(
                                div()
                                    .flex()
                                    .items_baseline()
                                    .min_w_0()
                                    .text_size(self.appearance.message_size())
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(div().min_w_0().truncate().child(stem))
                                    .when_some(ext, |d, suffix| {
                                        d.child(div().flex_none().child(format!(".{suffix}")))
                                    }),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(4.))
                                    .min_w_0()
                                    .text_size(self.appearance.message_caption())
                                    .when(!meta.is_empty(), |d| {
                                        d.child(
                                            div()
                                                .flex_none()
                                                .text_color(if blue {
                                                    rgb(0xd0e6ff)
                                                } else {
                                                    appearance::light_tone(0x718196)
                                                })
                                                .child(format!("{meta} ·")),
                                        )
                                    })
                                    .child(
                                        div()
                                            .truncate()
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(if blue {
                                                rgb(0xffffff)
                                            } else {
                                                appearance::light_tone(0x146fc8)
                                            })
                                            .child(action),
                                    ),
                            ),
                    )
                    .on_click(cx.listener(move |v, _, w, cx| {
                        if kind == MediaKind::Document {
                            v.export_file(target.clone(), &name, w, cx)
                        } else {
                            v.open_media(target.clone(), kind, w, cx)
                        }
                    }))
                    .into_any_element(),
            );
        }
        let room = &self.current.as_ref()?.id;
        let key = Key::Attachment(room.clone(), post.id.clone());
        let label = if kind == MediaKind::Video {
            tr::open_video()
        } else {
            tr::open_image()
        };
        let loaded = matches!(self.images.cached(&key), Some(Some(_)));
        let t = window.map_or(1., |w| {
            self.appearance
                .motion
                .sample(w, format!("thumbnail-{}", post.id), loaded, 140, cx)
                .1
        });
        let slot = div()
            .when(loaded, |d| d.opacity(t))
            .flex()
            .items_center()
            .justify_center()
            .w(px(224.))
            .max_w_full()
            .h(px(144.))
            .rounded_lg()
            .border_1()
            .border_color(appearance::media_outline())
            .bg(rgba(0x7094af18))
            .text_sm()
            .when(!blue, |d| d.text_color(appearance::light_tone(0x2479b3)));
        Some(
            self.image_slot(slot, key, label, cx)
                .id(format!("inline-{}", post.id))
                .role(Role::Button)
                .aria_label(label)
                .tab_index(0)
                .cursor_pointer()
                .focus_visible(|d| d.border_1().border_color(tone(0x2484e8)))
                .on_click(cx.listener(move |v, _, w, cx| v.open_media(target.clone(), kind, w, cx)))
                .into_any_element(),
        )
    }
    pub(super) fn profile_photo(&self, initial: String, cx: &Context<Self>) -> Div {
        self.account_photo(initial, None, cx)
    }

    pub(super) fn account_photo(
        &self,
        initial: String,
        background: Option<&str>,
        cx: &Context<Self>,
    ) -> Div {
        let photo = div()
            .size(px(84.))
            .rounded_full()
            .border_1()
            .border_color(appearance::media_outline())
            .bg(rgb(0x599bd8))
            .flex()
            .items_center()
            .justify_center()
            .text_3xl()
            .text_color(rgb(0xffffff));
        if let Some(slot) = background {
            if self.desktop.background_profile(slot).is_none() {
                return photo.child(initial);
            }
            self.image_slot(photo, Key::Profile(slot.to_owned()), initial, cx)
        } else {
            self.image_slot(photo, Key::Avatar(None), initial, cx)
        }
    }

    pub(super) fn avatar(&self, chat: &Chat, size: f32, cx: &Context<Self>) -> Div {
        let key = (!chat.invited).then(|| Key::Avatar(Some(chat.id.clone())));
        self.portrait(&chat.id, &chat.title, size, key, cx)
    }

    pub(super) fn member_photo(
        &self,
        room: &str,
        user: &str,
        name: &str,
        size: f32,
        cx: &Context<Self>,
    ) -> Div {
        self.portrait(
            user,
            name,
            size,
            Some(Key::Member(room.into(), user.into())),
            cx,
        )
    }

    pub(super) fn search_portrait(
        &self,
        room: &str,
        user: Option<&str>,
        name: &str,
        cx: &Context<Self>,
    ) -> Div {
        let key = match user {
            Some(id) => Key::Member(room.into(), id.into()),
            None => Key::Avatar(Some(room.into())),
        };
        // Searching local history must not request thumbnails for every match.
        let cached = self.images.fresh(&key).is_some().then_some(key);
        self.portrait(user.unwrap_or(room), name, 34., cached, cx)
    }

    pub(super) fn sample_reader(&self, name: &str, size: f32, cx: &Context<Self>) -> Div {
        self.portrait(name, name, size, None, cx)
    }

    fn portrait(
        &self,
        id: &str,
        name: &str,
        size: f32,
        key: Option<Key>,
        cx: &Context<Self>,
    ) -> Div {
        let palette = [
            0x599bd8, 0x8564d9, 0x229e85, 0xd95876, 0xe17f43, 0x2783d6, 0xc45991,
        ];
        let color = id
            .bytes()
            .fold(0usize, |n, b| (n * 31 + b as usize) % palette.len());
        let initials: String = name
            .split_whitespace()
            .filter_map(|s| s.chars().find(|c| c.is_alphanumeric()))
            .take(2)
            .collect();
        let slot = div()
            .size(px(size))
            .flex_none()
            .rounded_full()
            .border_1()
            .border_color(appearance::media_outline())
            .bg(rgb(palette[color]))
            .flex()
            .items_center()
            .justify_center()
            .text_color(rgb(0xffffff))
            .text_size(px(size * 0.34))
            .font_weight(FontWeight::SEMIBOLD);
        match key {
            Some(key) => self.image_slot(slot, key, initials.to_uppercase(), cx),
            None => slot.child(initials.to_uppercase()),
        }
    }
}

#[cfg(all(test, feature = "desktop-tests"))]
mod tests {
    use super::{Duration, Images, Instant, Key};
    #[test]
    fn avatar_stays_visible_during_refresh_until_removed() {
        gpui_kit::TestAppContext::single().update(|cx| {
            let mut images = Images::default();
            let image = super::Image::from_bytes(
                super::ImageFormat::Png,
                element_native::display_photo(include_bytes!("../prototype/img/44.jpg")).unwrap(),
            )
            .to_image_data(cx.svg_renderer())
            .unwrap();
            for key in [
                Key::Avatar(Some("room".into())),
                Key::Member("room".into(), "user".into()),
            ] {
                images.insert(key.clone(), Some(image.clone()), cx);
                #[cfg(target_os = "macos")]
                if matches!(key, Key::Avatar(_)) {
                    let avatar = images.call_avatar("room").unwrap();
                    assert!(avatar.len().is_multiple_of(4));
                    let png: ruma::serde::Base64 = ruma::serde::Base64::parse(avatar).unwrap();
                    let decoded =
                        super::Image::from_bytes(super::ImageFormat::Png, png.as_bytes().to_vec())
                            .to_image_data(cx.svg_renderer())
                            .unwrap();
                    assert_eq!(decoded.as_bytes(0), image.as_bytes(0));
                    assert!(images.call_avatar("other").is_none());
                }
                images.ready.get_mut(&key).unwrap().0 = Instant::now() - Duration::from_secs(301);
                assert!(images.fresh(&key).is_none());
                assert!(matches!(images.cached(&key), Some(Some(_))));
                images.finish(key.clone(), Err(super::ChatError::Network), cx);
                assert!(matches!(images.fresh(&key), Some(Some(_))));
                images.finish(key.clone(), Err(super::ChatError::Attachment), cx);
                assert!(matches!(images.cached(&key), Some(None)));
            }
        });
    }

    #[test]
    fn failed_images_retry_and_cache_stays_bounded() {
        gpui_kit::TestAppContext::single().update(|cx| {
            let mut images = Images::default();
            let key = Key::Avatar(Some("room".into()));
            images.insert(key.clone(), None, cx);
            assert!(matches!(images.cached(&key), Some(None)));
            images.ready.get_mut(&key).unwrap().0 = Instant::now() - Duration::from_secs(31);
            assert!(images.fresh(&key).is_none());
            for i in 0..128 {
                images.insert(Key::Attachment("room".into(), i.to_string()), None, cx);
            }
            assert_eq!(images.ready.len(), 33);
            assert!(
                !images
                    .ready
                    .contains_key(&Key::Attachment("room".into(), "0".into()))
            );
            let avatar = Key::Avatar(Some("visible".into()));
            images.insert(avatar.clone(), None, cx);
            for i in 0..150 {
                images.insert(Key::Attachment("room".into(), i.to_string()), None, cx);
            }
            assert!(images.cached(&avatar).is_some());
            images.clear(cx);
            assert!(images.ready.is_empty());
        });
    }
}
