//! Tries on this Mac what can be done in a window that isn't in front,
//! without the pointer, the front or the clipboard: the same as
//! `examples/behind` does on Windows, with the same page.
//!
//!   cargo run -p screen --example behind_mac -- <folder>
//!
//! It opens TextEdit, the Calculator, Safari and Chrome behind the Finder:
//! it is for a Mac nobody is at, such as the one that builds the
//! application. For each way it says whether it worked, how long it took, and
//! whether the front, the pointer or the clipboard were taken: here macOS
//! says it.

#[cfg(not(target_os = "macos"))]
fn main() {
    println!("this is for a Mac: the one for Windows is `behind`");
}

#[cfg(target_os = "macos")]
#[path = "behind/serves.rs"]
mod serves;

#[cfg(target_os = "macos")]
fn main() {
    std::thread::spawn(|| {
        let done = std::panic::catch_unwind(trial::all);
        println!("ended: {}", if done.is_ok() { "whole" } else { "it broke" });
        std::process::exit(i32::from(done.is_err()));
    });
    // Some things are asked on the first thread.
    objc2_core_foundation::CFRunLoop::run();
}

#[cfg(target_os = "macos")]
mod trial {
    use block2::RcBlock;
    use objc2::{AnyThread as _, rc::autoreleasepool};
    use objc2_app_kit::{
        NSApplicationActivationOptions, NSPasteboard, NSRunningApplication, NSWorkspace,
    };
    use objc2_application_services::{AXError, AXUIElement, AXValue, AXValueType};
    use objc2_core_foundation::{
        CFArray, CFBoolean, CFNumber, CFRetained, CFString, CFType, CGPoint, CGRect, CGSize,
    };
    use objc2_core_graphics::{
        CGBitmapContextCreate, CGColorSpace, CGContext, CGEvent, CGEventField, CGEventFlags,
        CGEventType, CGImage, CGImageAlphaInfo, CGImageByteOrderInfo, CGMouseButton,
        CGScrollEventUnit,
    };
    use objc2_foundation::NSError;
    use objc2_screen_capture_kit::{
        SCContentFilter, SCScreenshotManager, SCShareableContent, SCStreamConfiguration,
    };
    use std::{
        ffi::c_void,
        path::{Path, PathBuf},
        process::Command,
        ptr::NonNull,
        sync::mpsc::channel,
        thread::sleep,
        time::{Duration, Instant},
    };

    #[link(name = "ApplicationServices", kind = "framework")]
    unsafe extern "C" {
        /// The number of the window an element is. macOS has no public way.
        fn _AXUIElementGetWindow(element: &AXUIElement, window: *mut u32) -> AXError;
    }

    fn moment(milliseconds: u64) {
        sleep(Duration::from_millis(milliseconds));
    }

    /// A part of an application.
    #[derive(Clone)]
    struct Node(CFRetained<AXUIElement>);

    impl Node {
        fn app(process: i32) -> Self {
            // SAFETY: a process that is gone answers nothing.
            let node = Self(unsafe { AXUIElement::new_application(process) });
            // SAFETY: it only sets how long this program waits.
            let _ = unsafe { node.0.set_messaging_timeout(2.) };
            // Without it, Chrome tells nothing of its pages.
            node.put("AXManualAccessibility", CFBoolean::new(true));
            node.put("AXEnhancedUserInterface", CFBoolean::new(true));
            node
        }

        fn ask(&self, name: &str) -> Option<CFRetained<CFType>> {
            let mut value: *const CFType = std::ptr::null();
            // SAFETY: what is written is this program's to give back.
            unsafe {
                let told = self
                    .0
                    .copy_attribute_value(&CFString::from_str(name), NonNull::from(&mut value));
                let value = CFRetained::from_raw(NonNull::new(value.cast_mut())?);
                (told == AXError::Success).then_some(value)
            }
        }

        fn words(&self, name: &str) -> String {
            let said = |value: &CFType| Some(value.downcast_ref::<CFString>()?.to_string());
            self.ask(name).and_then(|value| said(&value)).unwrap_or_default()
        }

        fn number(&self, name: &str) -> Option<f64> {
            self.ask(name)?.downcast_ref::<CFNumber>()?.as_f64()
        }

        fn nodes(&self, name: &str) -> Vec<Node> {
            let Some(value) = self.ask(name) else { return Vec::new() };
            let value = match value.downcast::<AXUIElement>() {
                Ok(one) => return vec![Node(one)],
                Err(value) => value,
            };
            let Ok(all) = value.downcast::<CFArray>() else { return Vec::new() };
            // SAFETY: each is looked at for what it is before it is used.
            let all = unsafe { CFRetained::cast_unchecked::<CFArray<CFType>>(all) };
            all.iter().filter_map(|one| one.downcast::<AXUIElement>().ok().map(Node)).collect()
        }

        /// Its middle.
        fn place(&self) -> Option<CGPoint> {
            fn shape<T: Default>(value: &CFType, kind: AXValueType) -> Option<T> {
                let mut shape = T::default();
                let value = value.downcast_ref::<AXValue>()?;
                // SAFETY: what is written is of the kind asked, which `T` is.
                unsafe { value.value(kind, NonNull::from(&mut shape).cast::<c_void>()) }
                    .then_some(shape)
            }
            let at: CGPoint = shape(&*self.ask("AXPosition")?, AXValueType::CGPoint)?;
            let size: CGSize = shape(&*self.ask("AXSize")?, AXValueType::CGSize)?;
            Some(CGPoint::new(at.x + size.width / 2., at.y + size.height / 2.))
        }

        fn window(&self) -> Option<u32> {
            let mut id = 0;
            // SAFETY: the number is written to during the call only.
            let told = unsafe { _AXUIElementGetWindow(&self.0, &mut id) };
            (told == AXError::Success && id != 0).then_some(id)
        }

        fn put(&self, name: &str, value: &CFType) -> bool {
            // SAFETY: a value of the wrong kind is refused by the application.
            let told = unsafe { self.0.set_attribute_value(&CFString::from_str(name), value) };
            told == AXError::Success
        }

        fn act(&self, name: &str) -> bool {
            // SAFETY: what it can't do is refused by the application.
            let told = unsafe { self.0.perform_action(&CFString::from_str(name)) };
            told == AXError::Success
        }

        fn called(&self) -> [String; 4] {
            ["AXTitle", "AXDescription", "AXValue", "AXPlaceholderValue"].map(|name| self.words(name))
        }

        /// The first part of one of these roles that has this name.
        fn find(&self, roles: &[&str], name: &str) -> Option<Node> {
            let mut left = vec![self.clone()];
            let mut looked = 0;
            while let Some(node) = left.pop() {
                looked += 1;
                if looked > 6000 {
                    return None;
                }
                if roles.contains(&node.words("AXRole").as_str())
                    && (name.is_empty() || node.called().iter().any(|called| called.trim() == name))
                {
                    return Some(node);
                }
                let mut inside = node.nodes("AXChildren");
                inside.reverse();
                left.extend(inside);
            }
            None
        }
    }

    fn running(name: &str) -> Option<i32> {
        let all = NSWorkspace::sharedWorkspace().runningApplications();
        all.iter()
            .find(|app| app.localizedName().is_some_and(|called| called.to_string() == name))
            .map(|app| app.processIdentifier())
    }

    /// Opens it behind what is in front.
    fn open(name: &str, what: Option<&str>) -> Option<(i32, Node)> {
        let mut command = Command::new("/usr/bin/open");
        command.args(["-g", "-a", name]).args(what);
        if !command.status().is_ok_and(|done| done.success()) {
            return None;
        }
        let until = Instant::now() + Duration::from_secs(20);
        while Instant::now() < until {
            if let Some(process) = running(name) {
                let node = Node::app(process);
                if !node.nodes("AXWindows").is_empty() {
                    moment(1500);
                    return Some((process, node));
                }
            }
            moment(200);
        }
        None
    }

    fn application(process: i32) -> Option<objc2::rc::Retained<NSRunningApplication>> {
        NSRunningApplication::runningApplicationWithProcessIdentifier(process)
    }

    fn front() -> String {
        NSWorkspace::sharedWorkspace()
            .frontmostApplication()
            .and_then(|app| app.localizedName())
            .map(|name| name.to_string())
            .unwrap_or_default()
    }

    fn pointer() -> (i32, i32) {
        CGEvent::new(None).map_or((0, 0), |now| {
            let at = CGEvent::location(Some(&now));
            (at.x as i32, at.y as i32)
        })
    }

    /// What the user would feel, if they were in the window in front.
    #[derive(PartialEq)]
    struct Felt {
        front: String,
        pointer: (i32, i32),
        clipboard: isize,
    }

    impl Felt {
        fn now() -> Self {
            Self {
                front: front(),
                pointer: pointer(),
                clipboard: NSPasteboard::generalPasteboard().changeCount(),
            }
        }
    }

    /// Posts letters to one application, wherever the keyboard is.
    fn letters(process: i32, text: &str) -> bool {
        let units: Vec<u16> = text.encode_utf16().collect();
        for down in [true, false] {
            let Some(event) = CGEvent::new_keyboard_event(None, 0, down) else { return false };
            CGEvent::set_flags(Some(&event), CGEventFlags::empty());
            // SAFETY: the letters are read during the call.
            unsafe {
                CGEvent::keyboard_set_unicode_string(Some(&event), units.len() as _, units.as_ptr());
            }
            CGEvent::post_to_pid(process, Some(&event));
        }
        true
    }

    fn key(process: i32, key: u16, held: CGEventFlags) -> bool {
        for down in [true, false] {
            let Some(event) = CGEvent::new_keyboard_event(None, key, down) else { return false };
            CGEvent::set_flags(Some(&event), held);
            CGEvent::post_to_pid(process, Some(&event));
            moment(12);
        }
        true
    }

    fn click(process: i32, window: Option<u32>, at: CGPoint) -> bool {
        for kind in [CGEventType::MouseMoved, CGEventType::LeftMouseDown, CGEventType::LeftMouseUp] {
            let Some(event) = CGEvent::new_mouse_event(None, kind, at, CGMouseButton::Left) else {
                return false;
            };
            CGEvent::set_integer_value_field(Some(&event), CGEventField::MouseEventClickState, 1);
            // Which window it is for: the pointer isn't there to say it.
            if let Some(window) = window {
                for field in [
                    CGEventField::MouseEventWindowUnderMousePointer,
                    CGEventField::MouseEventWindowUnderMousePointerThatCanHandleThisEvent,
                ] {
                    CGEvent::set_integer_value_field(Some(&event), field, window.into());
                }
            }
            CGEvent::post_to_pid(process, Some(&event));
            moment(15);
        }
        true
    }

    fn wheel(process: i32, at: CGPoint) -> bool {
        let Some(event) = CGEvent::new_scroll_wheel_event2(None, CGScrollEventUnit::Line, 1, -9, 0, 0)
        else {
            return false;
        };
        CGEvent::set_location(Some(&event), at);
        CGEvent::post_to_pid(process, Some(&event));
        true
    }

    /// The picture of one window: the share of it that isn't black, whether
    /// the orange surface of the page is in it, and how long it took.
    fn picture(window: u32, to: &Path) -> Result<(usize, bool, Duration), String> {
        let start = Instant::now();
        let (answer, answered) = channel();
        let failed = |error: *mut NSError| {
            // SAFETY: the error lives for the time of the call, or is none.
            unsafe { error.as_ref() }
                .map_or("macOS gave nothing".to_string(), |error| error.localizedDescription().to_string())
        };
        let taken = {
            let answer = answer.clone();
            RcBlock::new(move |image: *mut CGImage, error: *mut NSError| {
                // SAFETY: the picture lives for the time of the call, or is none.
                let _ = answer.send(match unsafe { image.as_ref() } {
                    Some(image) => Ok(pixels(image)),
                    None => Err(failed(error)),
                });
            })
        };
        let told = RcBlock::new(move |content: *mut SCShareableContent, error: *mut NSError| {
            // SAFETY: the content lives for the time of the call, or is none,
            // and what is asked is whole.
            unsafe {
                let Some(content) = content.as_ref() else {
                    let _ = answer.send(Err(failed(error)));
                    return;
                };
                let all = content.windows();
                let Some(found) = all.iter().find(|one| one.windowID() == window) else {
                    let _ = answer.send(Err("macOS doesn't list that window".into()));
                    return;
                };
                let filter = SCContentFilter::initWithDesktopIndependentWindow(
                    SCContentFilter::alloc(),
                    &found,
                );
                let wanted = SCStreamConfiguration::new();
                wanted.setWidth(found.frame().size.width as usize);
                wanted.setHeight(found.frame().size.height as usize);
                wanted.setShowsCursor(false);
                SCScreenshotManager::captureImageWithFilter_configuration_completionHandler(
                    &filter,
                    &wanted,
                    Some(&taken),
                );
            }
        });
        // SAFETY: the block is kept by macOS until it was called. Those out
        // of sight are wanted too.
        unsafe {
            SCShareableContent::getShareableContentExcludingDesktopWindows_onScreenWindowsOnly_completionHandler(
                true, false, &told,
            );
        }
        let (width, height, bytes) =
            answered.recv_timeout(Duration::from_secs(4)).unwrap_or(Err("macOS didn't answer".into()))?;
        let took = start.elapsed();
        let mut file = b"BM".to_vec();
        file.extend((54 + bytes.len() as u32).to_le_bytes());
        file.extend([0; 4]);
        file.extend(54_u32.to_le_bytes());
        file.extend(40_u32.to_le_bytes());
        file.extend((width as i32).to_le_bytes());
        file.extend((-(height as i32)).to_le_bytes());
        file.extend(1_u16.to_le_bytes());
        file.extend(32_u16.to_le_bytes());
        file.extend([0; 24]);
        file.extend(&bytes);
        let _ = std::fs::write(to, file);
        let lit = bytes.as_chunks::<4>().0.iter().filter(|one| one[..3] != [0, 0, 0]).count();
        // Each screen has its own colours: near is enough.
        let near = |one: &[u8; 4]| one[0] < 0x70 && one[1].abs_diff(0x90) < 24 && one[2] > 0xd0;
        let orange = bytes.as_chunks::<4>().0.iter().filter(|one| near(one)).count();
        Ok((lit * 100 / (bytes.len() / 4).max(1), orange > 2000, took))
    }

    fn pixels(image: &CGImage) -> (usize, usize, Vec<u8>) {
        let (width, height) = (CGImage::width(Some(image)), CGImage::height(Some(image)));
        let mut bytes = vec![0_u8; width * height * 4];
        let colours = CGColorSpace::new_device_rgb();
        // SAFETY: the picture is drawn within `bytes`, which has four of them
        // for each pixel and outlives the drawing.
        let drawn = unsafe {
            CGBitmapContextCreate(
                bytes.as_mut_ptr().cast(),
                width,
                height,
                8,
                width * 4,
                colours.as_deref(),
                CGImageAlphaInfo::NoneSkipFirst.0 | CGImageByteOrderInfo::Order32Little.0,
            )
        };
        if let Some(drawn) = &drawn {
            let whole = CGRect::new(CGPoint::new(0., 0.), CGSize::new(width as f64, height as f64));
            CGContext::draw_image(Some(drawn), whole, Some(image));
        }
        drop(drawn);
        (width, height, bytes)
    }

    #[derive(Clone, Copy, PartialEq)]
    enum State {
        Behind,
        Minimised,
        Hidden,
    }

    const STATES: [(State, &str); 3] =
        [(State::Behind, "behind"), (State::Minimised, "minimised"), (State::Hidden, "hidden")];

    /// Puts it there, with the Finder in front.
    fn put(process: i32, app: &Node, state: State) {
        if let Some(running) = application(process) {
            if state == State::Hidden {
                let _ = running.hide();
            } else if running.isHidden() {
                let _ = running.unhide();
            }
        }
        for window in app.nodes("AXWindows") {
            window.put("AXMinimized", CFBoolean::new(state == State::Minimised));
        }
        moment(1200);
        if let Some(finder) = running("Finder").and_then(application) {
            let _ = finder.activateWithOptions(NSApplicationActivationOptions::empty());
        }
        moment(700);
    }

    /// Does one thing, and says what came of it. `worked` is asked until it
    /// says yes.
    fn try_one(what: &str, way: &str, does: impl FnOnce() -> Option<bool>, worked: impl Fn() -> bool) {
        let before = Felt::now();
        let start = Instant::now();
        let accepted = does();
        let until = Instant::now() + Duration::from_millis(1500);
        let mut came = false;
        while accepted.is_some() && !came && Instant::now() < until {
            came = worked();
            if !came {
                moment(5);
            }
        }
        let took = start.elapsed().as_secs_f64() * 1000.;
        moment(200);
        let after = Felt::now();
        let mut besides = Vec::new();
        if before.front != after.front {
            besides.push(format!("the front went to {}", after.front));
        }
        if before.pointer != after.pointer {
            besides.push("the pointer moved".into());
        }
        if before.clipboard != after.clipboard {
            besides.push("the clipboard changed".into());
        }
        println!(
            "{} {what} [{way}] {took:.0} ms{}{}",
            if came { "yes" } else { "NO " },
            match accepted {
                None => ", there is no such part",
                Some(false) => ", refused",
                Some(true) => "",
            },
            if besides.is_empty() { String::new() } else { format!("  !! {}", besides.join(", ")) },
        );
    }

    fn see(name: &str, state: &str, app: &Node, folder: &Path) {
        let Some(window) = app.nodes("AXWindows").first().and_then(Node::window) else {
            return println!("NO  a picture: it has no window");
        };
        for _ in 0..2 {
            match picture(window, &folder.join(format!("{name}-{state}.bmp"))) {
                Ok((lit, orange, took)) => println!("yes a picture [one window]: {took:?}, {lit} % drawn, the surface seen: {orange}"),
                Err(why) => println!("NO  a picture [one window]: {why}"),
            }
        }
    }

    pub fn all() {
        autoreleasepool(|_| {
            let folder = PathBuf::from(std::env::args().nth(1).unwrap_or_else(|| "trial".into()));
            std::fs::create_dir_all(&folder).expect("the folder");
            let folder = folder.canonicalize().expect("the folder");
            calculator(&folder);
            text_edit(&folder);
            for browser in ["Safari", "Google Chrome"] {
                page(browser, &folder);
            }
        });
    }

    const BUTTONS: &[&str] = &["AXButton"];
    const FIELDS: &[&str] = &["AXTextField", "AXTextArea"];

    fn calculator(folder: &Path) {
        println!("\n== Calculator");
        let Some((process, app)) = open("Calculator", None) else {
            return println!("NO  it isn't opened");
        };
        for (state, called) in STATES {
            put(process, &app, state);
            println!("\n-- {called}, {} in front", front());
            see("Calculator", called, &app, folder);
            let press = |names: &[&str]| {
                names.iter().find_map(|name| app.find(BUTTONS, name)).map(|one| one.act("AXPress"))
            };
            let shows = |text: &str| {
                let mut left = app.nodes("AXWindows");
                while let Some(node) = left.pop() {
                    if node.words("AXRole") == "AXStaticText"
                        && node.words("AXValue").replace(['\u{200e}', '\u{200f}'], "").trim() == text
                    {
                        return true;
                    }
                    left.extend(node.nodes("AXChildren"));
                }
                false
            };
            for names in [&["All Clear", "AC", "Clear"][..], &["7", "Seven"], &["Add", "+"], &["5", "Five"]] {
                let _ = press(names);
                moment(120);
            }
            try_one("press buttons, 7 + 5", "AXPress", || press(&["Equals", "="]), || shows("12"));
        }
        if let Some(running) = application(process) {
            running.terminate();
        }
    }

    fn text_edit(folder: &Path) {
        println!("\n== TextEdit");
        let file = folder.join("letter.txt");
        let lines: String = (1..200).map(|line| format!("line {line}\n")).collect();
        std::fs::write(&file, lines).expect("a letter");
        let Some((process, app)) = open("TextEdit", Some(&file.to_string_lossy())) else {
            return println!("NO  it isn't opened");
        };
        for (state, called) in STATES {
            put(process, &app, state);
            println!("\n-- {called}, {} in front", front());
            see("TextEdit", called, &app, folder);
            let text = || app.nodes("AXWindows").iter().find_map(|window| window.find(&["AXTextArea"], ""));
            let holds = |what: &str| text().is_some_and(|text| text.words("AXValue").contains(what));
            let given = CFString::from_str(&format!("Élodie 👋 {called}\n{}", "more\n".repeat(200)));
            try_one("write", "AXValue", || Some(text()?.put("AXValue", &given)), || {
                holds(&format!("Élodie 👋 {called}"))
            });
            let given = CFString::from_str(&format!("at the caret, {called}. "));
            try_one("write at the caret", "AXSelectedText", || {
                Some(text()?.put("AXSelectedText", &given))
            }, || holds(&format!("at the caret, {called}")));
            try_one("write", "letters posted", || Some(letters(process, &format!("Zoé {called} "))), || {
                holds(&format!("Zoé {called}"))
            });
            let chosen = || text().is_some_and(|text| text.words("AXSelectedText").len() > 500);
            try_one("Cmd+A", "key posted", || Some(key(process, 0, CGEventFlags::MaskCommand)), chosen);
            let _ = text().map(|text| text.put("AXSelectedText", &CFString::from_str("x")));
            moment(200);
            try_one("a menu, unopened", "AXPress", || {
                let bar = app.nodes("AXMenuBar").into_iter().next()?;
                Some(bar.find(&["AXMenuItem"], "Select All")?.act("AXPress"))
            }, chosen);
            let _ = text().map(|text| text.put("AXValue", &CFString::from_str(&"row\n".repeat(300))));
            moment(300);
            let bar = || app.nodes("AXWindows").first()?.find(&["AXScrollBar"], "");
            let gone = |from: f64| bar().and_then(|bar| bar.number("AXValue")).is_some_and(|now| now > from + 0.01);
            let _ = bar().map(|bar| bar.put("AXValue", &CFNumber::new_f64(0.)));
            moment(300);
            try_one("scroll", "AXValue of its bar", || Some(bar()?.put("AXValue", &CFNumber::new_f64(0.5))), || gone(0.3));
            let _ = bar().map(|bar| bar.put("AXValue", &CFNumber::new_f64(0.)));
            moment(300);
            try_one("scroll", "wheel posted", || Some(wheel(process, text()?.place()?)), || gone(0.));
        }
        // What was written isn't kept: nothing is asked.
        let _ = application(process).map(|running| running.forceTerminate());
    }

    fn page(browser: &str, folder: &Path) {
        println!("\n== {browser}");
        let book = folder.join(format!("{browser}.log"));
        let page = crate::serves::begin(std::fs::File::create(&book).expect("a file"), None);
        let Some((process, app)) = open(browser, Some(&page)) else {
            return println!("NO  it isn't opened");
        };
        moment(4000);
        // What the page wrote down since this was last asked.
        let said = |from: usize, what: &str| {
            std::fs::read_to_string(&book)
                .ok()
                .and_then(|all| all.get(from..).map(|new| new.lines().any(|line| line.starts_with(what))))
                .unwrap_or_default()
        };
        let long = || std::fs::metadata(&book).map_or(0, |told| told.len() as usize);
        for (state, called) in STATES {
            put(process, &app, state);
            println!("\n-- {called}, {} in front", front());
            see(browser, called, &app, folder);
            let find = |roles: &[&str], name: &str| {
                app.nodes("AXWindows").iter().find_map(|window| window.find(roles, name))
            };
            let window = || app.nodes("AXWindows").first().and_then(Node::window);
            let from = long();
            try_one("press", "AXPress", || Some(find(BUTTONS, "Save")?.act("AXPress")), || said(from, "save"));
            let from = long();
            try_one("press", "click posted", || {
                Some(click(process, window(), find(BUTTONS, "Save")?.place()?))
            }, || said(from, "save"));
            let from = long();
            try_one("tick", "AXPress", || {
                Some(find(&["AXCheckBox"], "Round corners")?.act("AXPress"))
            }, || said(from, "corners"));
            let from = long();
            let which = if state == State::Minimised { "Red" } else { "Blue" };
            try_one("choose", "AXPress", || Some(find(&["AXRadioButton"], which)?.act("AXPress")), || {
                said(from, "colour")
            });
            for (name, wrote) in
                [("Name", "name="), ("City", "city="), ("Notes", "notes="), ("Letter", "letter=")]
            {
                let from = long();
                let text = format!("Élodie 👋 {called}");
                try_one(&format!("write in {name}"), "AXValue", || {
                    Some(find(FIELDS, name)?.put("AXValue", &CFString::from_str(&text)))
                }, || said(from, &format!("{wrote}{text}")));
                let from = long();
                try_one(&format!("write in {name}"), "AXFocused, letters posted", || {
                    let field = find(FIELDS, name)?;
                    let focused = field.put("AXFocused", CFBoolean::new(true));
                    moment(150);
                    Some(focused & letters(process, "Zoé"))
                }, || said(from, wrote));
            }
            let from = long();
            try_one("Enter in a field", "AXFocused, key posted", || {
                let focused = find(FIELDS, "Name")?.put("AXFocused", CFBoolean::new(true));
                moment(150);
                Some(focused & key(process, 36, CGEventFlags::empty()))
            }, || said(from, "save"));
            let from = long();
            try_one("pick in a list box", "AXPress, AXPress", || {
                find(&["AXPopUpButton"], "Size")?.act("AXPress");
                moment(400);
                let wanted = if state == State::Minimised { "Large" } else { "Medium" };
                let item = app.find(&["AXMenuItem"], wanted)?;
                Some(item.act("AXPress"))
            }, || said(from, "size="));
            let from = long();
            try_one("bring into sight", "AXScrollToVisible", || {
                let row = find(&["AXStaticText"], "Line 60")?;
                Some(row.act("AXScrollToVisible"))
            }, || said(from, "scrolled"));
            let from = long();
            try_one("scroll", "wheel posted", || {
                Some(wheel(process, find(&["AXList"], "Lines")?.place()?))
            }, || said(from, "scrolled"));
            let from = long();
            try_one("a question it asks", "AXPress", || Some(find(BUTTONS, "Ask")?.act("AXPress")), || {
                said(from, "dialog open")
            });
            let from = long();
            try_one("the answer", "AXPress", || Some(find(BUTTONS, "Keep")?.act("AXPress")), || {
                said(from, "keep")
            });
            see(browser, &format!("{called}-after"), &app, folder);
        }
        let _ = application(process).map(|running| running.terminate());
    }
}
