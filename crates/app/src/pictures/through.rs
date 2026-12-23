//! From the ball to the one window, with the pointer then with the keys. The
//! window is the real one, which shows itself: on a hidden desktop only.

use super::{
    card::{Goes, peek},
    film::{HIGH, Tells, WIDE, whole},
    options,
    window::{kept, write_all},
};
use crate::{
    home::Home,
    native::{Native, Screen},
    pill::Pill,
    window::{self, Page},
};
use conversation::{Settings, engine::Shown, library::Library};
use gpui::{
    AnyWindowHandle, AppContext as _, AsyncApp, Entity, KeyDownEvent, KeyUpEvent, Keystroke, Modifiers,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PlatformInput, WindowHandle, point, px,
};
use speech::Language;
use std::{
    fs,
    path::Path,
    time::{Duration, Instant},
};

/// Where the ball is, alone; then in the card, with three under way and two of
/// before, what is in it.
const BALL: (f32, f32) = (520., 42.);
const FORM: (f32, f32) = (425., 105.);
const LAST: (f32, f32) = (435., 235.);
const SEE_ALL: (f32, f32) = (663., 208.);
const GEAR: (f32, f32) = (683., 306.);
/// With the form open.
const GEAR_UNDER: (f32, f32) = (683., 316.);

struct Hands {
    home: Entity<Home>,
    bar: WindowHandle<Pill>,
    screen: Screen,
}

impl Hands {
    /// It moves for that long.
    async fn waits(&self, milliseconds: u64, cx: &mut AsyncApp) -> anyhow::Result<()> {
        for _ in 0..milliseconds.div_ceil(16) {
            cx.background_executor().timer(Duration::from_millis(16)).await;
            self.bar.update(cx, |pill, window, cx| {
                pill.goes_on(Instant::now(), self.screen, cx);
                window.refresh();
            })?;
            let any: AnyWindowHandle = self.bar.into();
            any.update(cx, |_, window, cx| window.draw(cx).clear(cx))?;
        }
        Ok(())
    }

    async fn presses(&self, (x, y): (f32, f32), cx: &mut AsyncApp) -> anyhow::Result<()> {
        let (position, button, modifiers) = (point(px(x), px(y)), MouseButton::Left, Modifiers::default());
        let any: AnyWindowHandle = self.bar.into();
        for event in [
            PlatformInput::MouseMove(MouseMoveEvent { position, pressed_button: None, modifiers }),
            PlatformInput::MouseDown(MouseDownEvent { button, position, modifiers, click_count: 1, first_mouse: false }),
            PlatformInput::MouseUp(MouseUpEvent { button, position, modifiers, click_count: 1 }),
        ] {
            any.update(cx, |_, window, cx| {
                window.dispatch_event(event, cx);
                window.refresh();
                window.draw(cx).clear(cx);
            })?;
        }
        self.bar.update(cx, |pill, _, cx| pill.lets_go(cx))?;
        self.waits(900, cx).await
    }

    /// The pointer rests there, and the picture is of that.
    async fn points(&self, (x, y): (f32, f32), file: &Path, cx: &mut AsyncApp) -> anyhow::Result<()> {
        let any: AnyWindowHandle = self.bar.into();
        for _ in 0..24 {
            cx.background_executor().timer(Duration::from_millis(16)).await;
            // The hover is only seen while the system has the pointer over
            // the window, which it is told just before each frame.
            #[cfg(windows)]
            if let (Some(native), scale) = any.update(cx, |_, window, _| (Native::of(window), window.scale_factor()))? {
                native.is_pointed_at((x * scale) as u16, (y * scale) as u16);
            }
            #[cfg(not(windows))]
            any.update(cx, |_, window, cx| {
                let position = point(px(x), px(y));
                let moved = MouseMoveEvent { position, pressed_button: None, modifiers: Modifiers::default() };
                window.dispatch_event(PlatformInput::MouseMove(moved), cx)
            })?;
            self.bar.update(cx, |pill, window, cx| {
                pill.goes_on(Instant::now(), self.screen, cx);
                window.refresh();
            })?;
            any.update(cx, |_, window, cx| window.draw(cx).clear(cx))?;
        }
        self.shoots(file, cx)
    }

    async fn types(&self, key: &'static str, cx: &mut AsyncApp) -> anyhow::Result<()> {
        let keystroke = Keystroke::parse(key)?;
        let down = KeyDownEvent { keystroke: keystroke.clone(), is_held: false, prefer_character_input: false };
        let any: AnyWindowHandle = self.bar.into();
        // What has the keys is pressed as the key comes up.
        for event in [PlatformInput::KeyDown(down), PlatformInput::KeyUp(KeyUpEvent { keystroke })] {
            any.update(cx, |_, window, cx| {
                window.dispatch_event(event, cx);
                window.draw(cx).clear(cx);
            })?;
        }
        self.waits(100, cx).await
    }

    fn has_card(&self, cx: &mut AsyncApp) -> anyhow::Result<bool> {
        self.bar.update(cx, |pill, _, cx| pill.state(cx).1)
    }

    /// What the window is on, when it is open.
    fn page(&self, cx: &mut AsyncApp) -> Option<Page> {
        let window = cx.update(|cx| window::opened(cx))?;
        window.update(cx, |main, _, _| main.page().clone()).ok()
    }

    fn shoots(&self, file: &Path, cx: &mut AsyncApp) -> anyhow::Result<()> {
        let any: AnyWindowHandle = self.bar.into();
        any.update(cx, |_, window, _| window.render_to_image())??.save(file)?;
        Ok(())
    }
}

pub async fn all(folder: &Path, cx: &mut AsyncApp) -> anyhow::Result<()> {
    let kept = kept(folder, "through")?;
    write_all(&kept, Language::English)?;
    let earlier = Library::of(&kept).list();
    let on = |at: usize| Page::Entry(earlier[at].id.clone());
    let shown = Shown { earlier: earlier.clone(), ..Goes(Tells(Language::English)).all_of_it() };
    let home = cx.new(|_| Home::still_in(&kept, Settings::default(), shown));
    let bar = {
        let home = home.clone();
        cx.update(|cx| cx.open_window(options(WIDE, HIGH), |window, cx| cx.new(|cx| Pill::new(home, window, cx))))
            .await?
    };
    let (native, scale) = bar.update(cx, |_, window, _| (Native::of(window), window.scale_factor()))?;
    let screen = whole(scale);
    if let Some(native) = native {
        native.place(screen.whole);
    }
    let hands = Hands { home, bar, screen };
    // What begins was told: only the ball is left.
    hands.waits(6500, cx).await?;
    anyhow::ensure!(!hands.has_card(cx)? && hands.page(cx).is_none(), "only the ball is there");

    hands.presses(BALL, cx).await?;
    anyhow::ensure!(hands.has_card(cx)?, "the ball opens the card");
    hands.shoots(&folder.join("through-card.png"), cx)?;
    hands.presses(LAST, cx).await?;
    anyhow::ensure!(hands.page(cx) == Some(on(0)), "one of before opens the window on it: {:?}", hands.page(cx));
    anyhow::ensure!(!hands.has_card(cx)?, "and the card leaves");

    hands.presses(BALL, cx).await?;
    // As the engine does once it is asked for it.
    hands.home.update(cx, |home, _| home.shown.peek = Some(peek(1)));
    hands.presses(FORM, cx).await?;
    let looks = |cx: &mut AsyncApp| hands.bar.update(cx, |pill, _, _| pill.looks_at());
    anyhow::ensure!(looks(cx)? == Some(1) && hands.has_card(cx)?, "what is under way opens in the card");
    hands.shoots(&folder.join("through-under-way.png"), cx)?;
    hands.presses(GEAR_UNDER, cx).await?;
    anyhow::ensure!(!hands.has_card(cx)?, "the card leaves as the window comes");
    anyhow::ensure!(hands.page(cx) == Some(Page::Settings), "the gear opens the settings: {:?}", hands.page(cx));

    hands.home.update(cx, |home, _| home.shown.peek = None);
    hands.presses(BALL, cx).await?;
    let (gear, see_all) = (folder.join("through-gear.png"), folder.join("through-see-all.png"));
    hands.points(GEAR, &gear, cx).await?;
    hands.points(SEE_ALL, &see_all, cx).await?;
    // Each is lit under the pointer, and only then: a dot of its fill, beside
    // what is written.
    let (gear, see_all) = (image::open(gear)?.to_rgba8(), image::open(see_all)?.to_rgba8());
    let dot = |(x, y): (f32, f32)| ((x * scale) as u32, (y * scale) as u32);
    for (what, (x, y)) in [("the gear", dot((GEAR.0 - 11., GEAR.1))), ("the way to all", dot((SEE_ALL.0, SEE_ALL.1 - 10.)))] {
        anyhow::ensure!(gear.get_pixel(x, y) != see_all.get_pixel(x, y), "{what} isn't lit under the pointer");
    }
    hands.presses(SEE_ALL, cx).await?;
    anyhow::ensure!(!hands.has_card(cx)?, "the card leaves for the list");
    anyhow::ensure!(hands.page(cx) == Some(on(0)), "all of before isn't the settings: {:?}", hands.page(cx));

    // The same with the keys: past what sends, the four of what is under way,
    // the way to all of before and the first of them.
    hands.bar.update(cx, |pill, _, cx| pill.takes_keys(cx))?;
    let any: AnyWindowHandle = hands.bar.into();
    any.update(cx, |_, window, cx| window.blur(cx))?;
    hands.types("enter", cx).await?;
    hands.waits(900, cx).await?;
    anyhow::ensure!(hands.has_card(cx)?, "Enter opens the card");
    for _ in 0..8 {
        hands.types("tab", cx).await?;
    }
    hands.shoots(&folder.join("through-keys.png"), cx)?;
    hands.types("enter", cx).await?;
    hands.waits(900, cx).await?;
    anyhow::ensure!(hands.page(cx) == Some(on(1)), "the keys open the second of before: {:?}", hands.page(cx));

    hands.presses(BALL, cx).await?;
    anyhow::ensure!(hands.has_card(cx)?, "the ball opens the card again");
    hands.types("escape", cx).await?;
    hands.waits(900, cx).await?;
    anyhow::ensure!(!hands.has_card(cx)?, "Escape closes it");
    anyhow::ensure!(hands.page(cx) == Some(on(1)), "and leaves the window alone");

    if let Some(window) = cx.update(|cx| window::opened(cx)) {
        window.update(cx, |_, window, _| window.remove_window())?;
    }
    hands.bar.update(cx, |_, window, _| window.remove_window())?;
    fs::remove_dir_all(&kept)?;
    log::info!("through: the pointer and the keys go from the ball to the window");
    Ok(())
}
