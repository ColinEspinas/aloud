//! In the menu bar of a Mac.

use super::{Asked, Says};
use futures::channel::mpsc::UnboundedSender;
use objc2::{
    AnyThread as _, DefinedClass as _, MainThreadMarker, MainThreadOnly, define_class, msg_send,
    rc::Retained, sel,
};
use objc2_app_kit::{
    NSImage, NSMenu, NSMenuItem, NSSquareStatusItemLength, NSStatusBar, NSStatusItem,
};
use objc2_foundation::{NSData, NSObject, NSSize, NSString};

/// Its shape, twice as sharp as it is large: macOS gives it the color of what
/// is around it.
const SHAPE: &[u8] = include_bytes!("../../../../assets/menu-bar.png");
/// How large it is there, in points.
const SIDE: f64 = 18.;

const LINES: [Asked; 4] = [Asked::Opens, Asked::Pill, Asked::Settings, Asked::Quits];

define_class!(
    // SAFETY: NSObject asks nothing of what is made from it, and this has no
    // `Drop` of its own.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = UnboundedSender<Asked>]
    struct Chosen;

    impl Chosen {
        #[unsafe(method(chosen:))]
        fn chosen(&self, line: &NSMenuItem) {
            let asked = usize::try_from(line.tag()).ok().and_then(|at| LINES.get(at));
            if let Some(asked) = asked {
                let _ = self.ivars().unbounded_send(*asked);
            }
        }
    }
);

pub struct Icon {
    item: Retained<NSStatusItem>,
    /// What its lines tell, which they don't hold.
    chosen: Retained<Chosen>,
    main: MainThreadMarker,
}

impl Icon {
    pub fn new(says: Says, asks: UnboundedSender<Asked>) -> Option<Self> {
        let main = MainThreadMarker::new()?;
        let chosen = Chosen::alloc(main).set_ivars(asks);
        // SAFETY: NSObject is made so.
        let chosen: Retained<Chosen> = unsafe { msg_send![super(chosen), init] };
        let item = NSStatusBar::systemStatusBar().statusItemWithLength(NSSquareStatusItemLength);
        let Some(button) = item.button(main) else {
            log::warn!("icon: the menu bar gives it no place");
            return None;
        };
        match NSImage::initWithData(NSImage::alloc(), &NSData::with_bytes(SHAPE)) {
            Some(shape) => {
                shape.setSize(NSSize::new(SIDE, SIDE));
                shape.setTemplate(true);
                button.setImage(Some(&shape));
            }
            None => button.setTitle(&NSString::from_str(crate::words::NAME)),
        }
        button.setToolTip(Some(&NSString::from_str(crate::words::NAME)));
        let icon = Self { item, chosen, main };
        icon.says(says);
        log::info!("icon: it is in the menu bar");
        Some(icon)
    }

    pub fn says(&self, says: Says) {
        let menu = NSMenu::new(self.main);
        for line in says.menu() {
            let Some((asked, words)) = line else {
                menu.addItem(&NSMenuItem::separatorItem(self.main));
                continue;
            };
            let line = NSMenuItem::new(self.main);
            line.setTitle(&NSString::from_str(words));
            line.setTag(LINES.iter().position(|one| *one == asked).unwrap_or_default() as isize);
            // SAFETY: what it is told to is kept for as long as the menu, and
            // has a method of that name, which takes the line.
            unsafe {
                line.setTarget(Some(&self.chosen));
                line.setAction(Some(sel!(chosen:)));
            }
            menu.addItem(&line);
        }
        self.item.setMenu(Some(&menu));
    }

    pub fn goes(&self) {
        NSStatusBar::systemStatusBar().removeStatusItem(&self.item);
    }
}
