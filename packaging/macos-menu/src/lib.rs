//! AppKit's inline palette is not exposed by GPUI's NativeMenu builder.
use block2::RcBlock;
use objc2::{
    AnyThread, DefinedClass, MainThreadMarker, available, define_class, msg_send,
    rc::Retained,
    runtime::{AnyObject, Bool, NSObject},
    sel,
};
use objc2_app_kit::{
    NSFont, NSFontAttributeName, NSImage, NSMenu, NSMenuItem, NSMenuPresentationStyle,
    NSStringDrawing, NSView,
};
use objc2_foundation::{NSData, NSDictionary, NSPoint, NSRect, NSSize, NSString};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::cell::Cell;

pub enum Icon {
    Emoji(String),
    More,
    Svg(&'static [u8]),
}

pub struct Item<T> {
    pub title: String,
    pub icon: Icon,
    pub checked: bool,
    pub group: u8,
    pub action: T,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[name = "FederraMessageMenuTarget"]
    #[ivars = Cell<Option<usize>>]
    struct Target;

    impl Target {
        #[unsafe(method(choose:))]
        fn choose(&self, sender: &NSMenuItem) {
            self.ivars().set(usize::try_from(sender.tag()).ok());
        }
    }
);

fn emoji_image(emoji: &str) -> Retained<NSImage> {
    let text = NSString::from_str(emoji);
    let font = NSFont::systemFontOfSize(17.);
    // SAFETY: the only attribute is AppKit's font key paired with an NSFont.
    let attrs =
        NSDictionary::from_slices(&[unsafe { NSFontAttributeName }], &[&*font as &AnyObject]);
    let size = unsafe { text.sizeWithAttributes(Some(&attrs)) };
    let draw = RcBlock::new(move |_: NSRect| {
        unsafe { text.drawAtPoint_withAttributes(NSPoint::new(0., 0.), Some(&attrs)) };
        Bool::YES
    });
    NSImage::imageWithSize_flipped_drawingHandler(size, false, &draw)
}

pub struct Popup {
    view: Retained<NSView>,
    mtm: MainThreadMarker,
}

impl Popup {
    pub fn for_window(window: &impl HasWindowHandle) -> Option<Self> {
        let mtm = MainThreadMarker::new()?;
        let handle = window.window_handle().ok()?;
        let RawWindowHandle::AppKit(raw) = handle.as_raw() else {
            return None;
        };
        // SAFETY: the borrowed AppKit handle guarantees a live NSView. Retain it
        // on the main thread before deferring tracking beyond this event.
        let view = unsafe { Retained::retain(raw.ns_view.as_ptr().cast::<NSView>()) }?;
        Some(Self { view, mtm })
    }

    /// Run on the main thread outside the GPUI update that handled the click.
    pub fn show<T>(self, mut items: Vec<Item<T>>, label: &str, x: f64, y: f64) -> Option<T> {
        if !self.view.window()?.isVisible() || items.is_empty() {
            return None;
        }
        let mtm = self.mtm;
        let target = Target::alloc().set_ivars(Cell::new(None));
        // SAFETY: Target directly subclasses NSObject, with its ivars initialized.
        let target: Retained<Target> = unsafe { msg_send![super(target), init] };
        let menu = NSMenu::new(mtm);
        let reactions = NSMenu::new(mtm);
        let inline = available!(macos = 14.0);
        if inline {
            reactions.setPresentationStyle(NSMenuPresentationStyle::Palette);
        }
        let mut group = items[0].group;
        for (i, entry) in items.iter().enumerate() {
            if group != entry.group {
                menu.addItem(&NSMenuItem::separatorItem(mtm));
                group = entry.group;
            }
            let item = NSMenuItem::new(mtm);
            let title = NSString::from_str(&entry.title);
            item.setTitle(&title);
            item.setTag(i as isize);
            // SAFETY: the selector takes one NSMenuItem. The target lives through tracking.
            unsafe {
                item.setTarget(Some(&target));
                item.setAction(Some(sel!(choose:)));
            }
            match &entry.icon {
                Icon::Svg(bytes) => {
                    if let Some(icon) =
                        NSImage::initWithData(NSImage::alloc(), &NSData::with_bytes(bytes))
                    {
                        icon.setTemplate(true);
                        icon.setSize(NSSize::new(16., 16.));
                        item.setImage(Some(&icon));
                    }
                    menu.addItem(&item);
                }
                icon => {
                    if reactions.numberOfItems() == 0 {
                        let parent = NSMenuItem::new(mtm);
                        parent.setTitle(&NSString::from_str(label));
                        parent.setSubmenu(Some(&reactions));
                        menu.addItem(&parent);
                    }
                    if inline {
                        let image = match icon {
                            Icon::Emoji(key) => emoji_image(key),
                            _ => NSImage::imageWithSystemSymbolName_accessibilityDescription(
                                &NSString::from_str("ellipsis.circle"),
                                Some(&title),
                            )
                            .unwrap_or_else(|| emoji_image("…")),
                        };
                        item.setImage(Some(&image));
                        item.setToolTip(Some(&title));
                    } else if let Icon::Emoji(key) = icon {
                        item.setTitle(&NSString::from_str(key));
                    } else {
                        reactions.addItem(&NSMenuItem::separatorItem(mtm));
                    }
                    item.setState(entry.checked.into());
                    reactions.addItem(&item);
                }
            }
        }
        let y = if self.view.isFlipped() {
            y
        } else {
            self.view.bounds().size.height - y
        };
        menu.popUpMenuPositioningItem_atLocation_inView(None, NSPoint::new(x, y), Some(&self.view));
        let id = target.ivars().get()?;
        (id < items.len()).then(|| items.swap_remove(id).action)
    }
}
