use super::*;
use crate::{
    machine::{Button, Chord, Display, Done, Handling, Hands, Modifier},
    marks::Color,
    view::tests::element,
};
use std::sync::{
    atomic::{AtomicU64, Ordering},
    mpsc::{Receiver, channel},
};

const SCREEN: Area = Area { x: 0, y: 0, width: 1000, height: 700 };
const WINDOW: Area = Area { x: 100, y: 50, width: 800, height: 600 };
/// The bars of the window, which don't scroll.
const BARS: i32 = 60;

/// A window with a page in it, that is longer than what is seen.
#[derive(Clone)]
struct Page {
    window: Area,
    minimised: bool,
    /// How far it was scrolled.
    down: i32,
    right: i32,
    /// Which page it is.
    seed: i32,
    /// This part of the page is another each time it is looked at.
    film: Option<Area>,
    elements: Vec<Element>,
}

struct Pretend {
    page: Mutex<Page>,
    taken: AtomicU64,
}

impl Pretend {
    /// The color at a place of the page: lines of letters.
    fn shade(page: &Page, x: i32, y: i32, taken: i32) -> u8 {
        let mixed = |parts: [i32; 4]| {
            parts.into_iter().fold(0x9e37_79b9_u32, |mixed, part| {
                let mixed = (mixed ^ part as u32).wrapping_mul(0x0100_0193);
                mixed ^ mixed >> 15
            })
        };
        if page.film.is_some_and(|film| film.has(Point { x, y })) {
            return (mixed([x, y, taken, 0]) % 200) as u8;
        }
        let (line, row) = (y.div_euclid(24), y.rem_euclid(24));
        let letter =
            row < 12 && x.rem_euclid(200) < 150 && mixed([x / 2, line, row, page.seed]) % 7 < 2;
        if letter { 20 } else { 255 }
    }
}

impl Machine for Pretend {
    fn displays(&self) -> Vec<Display> {
        vec![Display { area: SCREEN, scale: 1. }]
    }
    fn pixels(&self, area: Area) -> Done<Pixels> {
        let taken = self.taken.fetch_add(1, Ordering::SeqCst) as i32;
        let page = lock(&self.page).clone();
        let mut bytes = Vec::with_capacity((area.width * area.height * 4) as usize);
        for y in area.y..area.y + area.height {
            for x in area.x..area.x + area.width {
                let (left, top) = (x - page.window.x, y - page.window.y);
                let shade = if page.minimised || !page.window.has(Point { x, y }) {
                    90
                } else if top < BARS {
                    if (left * 5 + top * 3) % 17 < 3 { 60 } else { 230 }
                } else {
                    Self::shade(&page, left + page.right, top - BARS + page.down, taken)
                };
                bytes.extend([shade, shade, shade, 255]);
            }
        }
        Ok(Pixels { width: area.width as u32, height: area.height as u32, bytes })
    }
    fn pointer(&self) -> Point {
        Point::default()
    }
    fn frames(&self) -> Vec<Frame> {
        let page = lock(&self.page);
        vec![Frame {
            id: 7,
            title: "A page".into(),
            program: "browser".into(),
            area: page.window,
            minimised: page.minimised,
        }]
    }
    fn elements(&self, _: isize, _: Area) -> Vec<Element> {
        lock(&self.page).elements.clone()
    }
    fn text(&self, _: isize) -> String {
        String::new()
    }
    fn element_at(&self, at: Point) -> Option<Element> {
        lock(&self.page).elements.iter().find(|one| one.area.has(at)).cloned()
    }
    fn focused(&self) -> Option<Element> {
        None
    }
    fn press(&self, _: Point, _: Button, _: u8, _: &[Modifier]) -> Done {
        Ok(())
    }
    fn hover(&self, _: Point) -> Done {
        Ok(())
    }
    fn drag(&self, _: Point, _: Point, _: &dyn Fn() -> bool) -> Done {
        Ok(())
    }
    fn scroll(&self, _: Point, _: i32, _: i32, _: &dyn Fn() -> bool) -> Done {
        Ok(())
    }
    fn write(&self, _: &str) -> Done {
        Ok(())
    }
    fn key(&self, _: &Chord) -> Done {
        Ok(())
    }
    fn handle(&self, _: isize, _: Handling) -> Done {
        Ok(())
    }
    fn open(&self, what: &str) -> Done<String> {
        Ok(what.into())
    }
    fn give_way(&self) {}
    fn watch(&self, _: bool) {}
    fn hands(&self) -> Hands {
        Hands::default()
    }
    fn stopped(&self) -> bool {
        false
    }
}

struct Tried {
    machine: Arc<Pretend>,
    drawings: Drawings,
    told: Receiver<Vec<Mark>>,
    _one: MutexGuard<'static, ()>,
}

/// One at a time: they draw a lot, and other tests measure how long things take.
static ONE: Mutex<()> = Mutex::new(());

/// Something of the page, on the screen.
const THING: Area = Area { x: 260, y: 350, width: 160, height: 24 };

impl Tried {
    fn new(shape: Shape, about: Option<Element>) -> Self {
        let page = Page {
            window: WINDOW,
            minimised: false,
            down: 300,
            right: 0,
            seed: 1,
            film: None,
            elements: about.clone().into_iter().collect(),
        };
        Self::of(page, shape, about)
    }

    fn of(page: Page, shape: Shape, about: Option<Element>) -> Self {
        let one = lock(&ONE);
        let machine = Arc::new(Pretend { page: Mutex::new(page), taken: AtomicU64::new(0) });
        let (tell, told) = channel();
        let drawings = Drawings::new(machine.clone(), move |marks| drop(tell.send(marks)));
        let mark = Mark { id: 1, shape, text: String::new(), color: Color::Red };
        drawings.draw(mark, about);
        let tried = Self { machine, drawings, told, _one: one };
        assert_eq!(tried.next().len(), 1);
        // It was looked at again.
        let films = lock(&tried.machine.page).film.is_some();
        let is_known = || films || lock(&tried.drawings.shared.kept).drawn[0].place.known;
        while !is_known() {
            std::thread::sleep(Duration::from_millis(2));
        }
        tried
    }

    fn next(&self) -> Vec<Mark> {
        self.told.recv_timeout(Duration::from_secs(8)).expect("it is told")
    }

    /// Changes the page, and tells where the drawing is once it follows.
    fn then(&self, change: impl Fn(&mut Page)) -> Option<Shape> {
        change(&mut lock(&self.machine.page));
        self.next().first().map(|mark| mark.shape.clone())
    }

    /// Changes the page, and nothing comes of it.
    fn stays(&self, change: impl Fn(&mut Page)) {
        change(&mut lock(&self.machine.page));
        std::thread::sleep(LOST * 3);
        let told = self.told.try_recv();
        assert!(told.is_err(), "{told:?}");
    }
}

fn far(x: i32, y: i32) -> Area {
    by(THING, Point { x, y })
}

#[test]
fn a_drawing_goes_with_the_page_that_scrolls() {
    let tried = Tried::new(Shape::Circle(THING), None);
    assert_eq!(tried.then(|page| page.down += 57), Some(Shape::Circle(far(0, -57))));
    assert_eq!(tried.then(|page| page.down += 100), Some(Shape::Circle(far(0, -157))));
    assert_eq!(tried.then(|page| page.down -= 257), Some(Shape::Circle(far(0, 100))));
    assert_eq!(tried.then(|page| page.right += 48), Some(Shape::Circle(far(-48, 100))));
    // Out of sight, it leaves, and doesn't come back.
    assert_eq!(tried.then(|page| page.down += 600), None);
    tried.stays(|page| page.down -= 600);
}

#[test]
fn a_drawing_goes_with_its_window() {
    let points = vec![Point { x: 300, y: 340 }, Point { x: 420, y: 380 }];
    let tried = Tried::new(Shape::Path(points), None);
    let there = |x: i32, y: i32| {
        Some(Shape::Path(vec![Point { x: 300 + x, y: 340 + y }, Point { x: 420 + x, y: 380 + y }]))
    };
    assert_eq!(tried.then(|page| page.window.x += 40), there(40, 0));
    // Both at once.
    let mut both = tried.then(|page| {
        page.window.y -= 30;
        page.down += 20;
    });
    // It may have been looked at between the two.
    if both != there(40, -50) {
        both = tried.next().first().map(|mark| mark.shape.clone());
    }
    assert_eq!(both, there(40, -50));
    assert_eq!(tried.then(|page| page.minimised = true), None);
}

#[test]
fn a_drawing_leaves_with_its_page() {
    let tried = Tried::new(Shape::Highlight(THING), None);
    assert_eq!(tried.then(|page| page.seed = 2), None);
}

#[test]
fn a_drawing_stays_on_what_only_changes() {
    let mut film = by(THING, Point { x: -WINDOW.x, y: 300 - WINDOW.y - BARS });
    film.height = 60;
    let tried = Tried::new(Shape::Box(Area { height: 60, ..THING }), None);
    tried.stays(|page| page.film = Some(film));
    // It still goes with the page: what is around it does.
    tried.stays(|page| page.film = None);
    assert_eq!(tried.then(|page| page.down += 30), Some(Shape::Box(Area { height: 60, ..far(0, -30) })));
}

#[test]
fn a_drawing_stays_on_a_film() {
    let all = Area { x: 0, y: 0, width: 4000, height: 4000 };
    let page = Page {
        window: WINDOW,
        minimised: false,
        down: 300,
        right: 0,
        seed: 1,
        film: Some(all),
        elements: Vec::new(),
    };
    let tried = Tried::of(page, Shape::Circle(THING), None);
    tried.stays(|_| {});
    assert_eq!(tried.then(|page| page.window.x += 40), Some(Shape::Circle(far(40, 0))));
    assert_eq!(tried.then(|page| page.minimised = true), None);
}

#[test]
fn a_drawing_leaves_what_another_window_covers() {
    let button = Element { area: THING, ..element("button", "Export", 0, 0) };
    let tried = Tried::new(Shape::Circle(THING), Some(button));
    // The page is as it was, under what comes over it.
    let shape = tried.then(|page| {
        page.seed = 9;
        page.elements.insert(0, Element { area: WINDOW, ..element("window", "Other", 0, 0) });
    });
    assert_eq!(shape, None);
}

#[test]
fn what_a_page_puts_elsewhere_is_known_by_its_name() {
    let button = Element { area: THING, ..element("button", "Export", 0, 0) };
    let tried = Tried::new(Shape::Arrow(THING), Some(button));
    let there = Area { x: 500, y: 200, width: 90, height: 30 };
    let shape = tried.then(|page| {
        page.seed = 3;
        page.elements[0].area = there;
    });
    assert_eq!(shape, Some(Shape::Arrow(there)));
    // There are two of them: either may be another.
    let shape = tried.then(|page| {
        page.seed = 4;
        page.elements[0].area = THING;
        page.elements.push(Element { area: far(300, 0), ..page.elements[0].clone() });
    });
    assert_eq!(shape, None);
}

#[test]
fn nothing_is_looked_at_when_nothing_is_drawn() {
    let tried = Tried::new(Shape::Circle(THING), None);
    tried.drawings.remove(1);
    assert_eq!(tried.next(), []);
    while lock(&tried.drawings.shared.kept).runs {
        std::thread::sleep(Duration::from_millis(2));
    }
    let before = tried.machine.taken.load(Ordering::SeqCst);
    std::thread::sleep(RESTS * 3);
    assert_eq!(tried.machine.taken.load(Ordering::SeqCst), before);
    // Nor for a note about nothing.
    let note = Mark { id: 2, shape: Shape::Note(None), text: "Hello".into(), color: Color::Red };
    tried.drawings.draw(note, None);
    assert_eq!(tried.next().len(), 1);
    std::thread::sleep(RESTS * 3);
    assert_eq!(tried.machine.taken.load(Ordering::SeqCst), before);
}

#[test]
fn a_button_isn_t_taken_for_another_like_it() {
    // The same thing every 80 rows, with other words around it.
    let mut like: Vec<Thread> = Vec::new();
    let mut now: Vec<Thread> = Vec::new();
    for row in 0..60 {
        let own = (20..40).contains(&row);
        let seal = if own { 1000 + row as u64 } else { 5000 + row as u64 };
        like.push(Thread { band: 0, at: row, seal, own });
    }
    for time in 0..4 {
        for row in 0..60 {
            let own = (20..40).contains(&row);
            let seal = if own { 1000 } else { 9000 * (time + 1) as u64 } + row as u64;
            now.push(Thread { band: 0, at: time * 80 + row, seal, own });
        }
    }
    let (_, share) = went(&like, &now, 0, 0).expect("something like it");
    assert!(share.own == 1. && share.whole < WHOLE, "{share:?}");
    // It is the third.
    for one in now.iter_mut().filter(|one| one.at / 80 == 2 && !one.own) {
        one.seal = 5000 + (one.at % 80) as u64;
    }
    let (by, share) = went(&like, &now, 0, 0).expect("it");
    assert!(by == 160 && share.is_same(), "{by}, {share:?}");
}
