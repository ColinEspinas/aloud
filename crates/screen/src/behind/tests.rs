use super::*;
use crate::{
    access::{Allowed, Lets, Need},
    doer::{Doer, Happened, Manners, Outcome, Pace},
    leave::Request,
    machine::NEEDS_FRONT,
    private::{Discreet, NAMELESS},
    risk::Question,
    script::{Part, Splitter},
    view::tests::element,
};
use std::{
    sync::mpsc::{Receiver, channel},
    time::Duration,
};

/// What was done, in the window or by hand.
type Book = Arc<Mutex<Vec<String>>>;

#[derive(Default)]
struct Of {
    frames: Vec<Frame>,
    elements: Vec<Element>,
    in_front: bool,
    /// The user pressed Escape twice.
    escaped: bool,
    /// It is a page, and the screen is off.
    asleep: bool,
    /// What it doesn't take from behind, by how it is written down.
    refuses: Option<&'static str>,
    /// What the user lets be done of the computer.
    allowed: Allowed,
    book: Book,
}

/// A window that writes down what is done in it.
#[derive(Clone, Default)]
struct Pretend(Arc<Mutex<Of>>);

impl Pretend {
    fn did(&self, what: String) -> Done {
        let of = lock(&self.0);
        if of.refuses.is_some_and(|refused| what.starts_with(refused)) {
            return Err(Trouble::needs_front());
        }
        lock(&of.book).push(format!("behind: {what}"));
        Ok(())
    }

    fn goes_in_front(&self, front: bool) {
        lock(&self.0).in_front = front;
    }
}

fn frame(id: isize, title: &str, area: (i32, i32, i32, i32)) -> Frame {
    let (x, y, width, height) = area;
    Frame {
        id,
        title: title.into(),
        program: "chrome".into(),
        area: Area { x, y, width, height },
        minimised: false,
    }
}

impl Window for Pretend {
    fn frames(&self) -> Vec<Frame> {
        lock(&self.0).frames.clone()
    }
    fn scale(&self) -> f32 {
        1.
    }
    fn picture(&self, frame: &Frame) -> Done<Pixels> {
        let (width, height) = (frame.area.width as u32, frame.area.height as u32);
        Ok(Pixels {
            width,
            height,
            bytes: vec![frame.id as u8; (width * height * 4) as usize],
        })
    }
    fn read(&self, _: &Pixels, _: Area, _: f32) -> Vec<Vec<Word>> {
        Vec::new()
    }
    fn elements(&self, _: isize, _: Area) -> Vec<Element> {
        lock(&self.0).elements.clone()
    }
    fn text(&self, _: isize) -> String {
        String::new()
    }
    fn at(&self, at: Point) -> Option<Element> {
        self.elements(0, Area::default()).into_iter().find(|element| element.area.has(at))
    }
    fn focused(&self) -> Option<Element> {
        None
    }
    fn press(&self, at: Point, times: u8) -> Done<Pressed> {
        self.did(format!("press {},{} x{times}", at.x, at.y))?;
        Ok(match self.at(at).map(|there| there.role) {
            Some("field") => Pressed::Field,
            Some("list box") => Pressed::List,
            _ => Pressed::Other,
        })
    }
    fn set(&self, text: &str) -> Done {
        self.did(format!("set {text}"))
    }
    fn choose(&self, text: &str) -> Done {
        self.did(format!("choose {text}"))
    }
    fn write(&self, text: &str) -> Done {
        self.did(format!("write {text}"))
    }
    fn key(&self, chord: &Chord) -> Done {
        self.did(format!("key {:?} {:?}", chord.held, chord.key))
    }
    fn scroll(&self, at: Point, right: i32, down: i32) -> Done {
        self.did(format!("scroll {},{} by {right},{down}", at.x, at.y))
    }
    fn close(&self, id: isize) -> Done {
        self.did(format!("close {id}"))
    }
    fn put_back(&self) -> Done {
        lock(&self.0).frames.iter_mut().for_each(|frame| frame.minimised = false);
        Ok(())
    }
    fn is_in_front(&self) -> bool {
        lock(&self.0).in_front
    }
    fn sleeps(&self) -> bool {
        lock(&self.0).asleep
    }
}

/// The user's computer: nothing may be done with it while they work.
struct Whole(Pretend);

impl Whole {
    fn did(&self, what: String) -> Done {
        lock(&lock(&self.0.0).book).push(format!("by hand: {what}"));
        Ok(())
    }
}

impl Machine for Whole {
    fn lets(&self, need: Need) -> Lets {
        let allowed = lock(&self.0.0).allowed;
        if need == Need::Screen { allowed.screen } else { allowed.acting }
    }
    fn displays(&self) -> Vec<Display> {
        Vec::new()
    }
    fn pixels(&self, _: Area) -> Done<Pixels> {
        Err(Trouble("not seen".into()))
    }
    fn pointer(&self) -> Point {
        Point::default()
    }
    fn frames(&self) -> Vec<Frame> {
        Vec::new()
    }
    fn elements(&self, _: isize, _: Area) -> Vec<Element> {
        Vec::new()
    }
    fn text(&self, _: isize) -> String {
        String::new()
    }
    fn element_at(&self, _: Point) -> Option<Element> {
        None
    }
    fn focused(&self) -> Option<Element> {
        None
    }
    fn press(&self, at: Point, _: Button, _: u8, _: &[Modifier]) -> Done {
        self.did(format!("press {},{}", at.x, at.y))
    }
    fn hover(&self, at: Point) -> Done {
        self.did(format!("hover {},{}", at.x, at.y))
    }
    fn drag(&self, _: Point, _: Point, _: &dyn Fn() -> bool) -> Done {
        self.did("drag".into())
    }
    fn scroll(&self, _: Point, _: i32, _: i32, _: &dyn Fn() -> bool) -> Done {
        self.did("scroll".into())
    }
    fn write(&self, text: &str) -> Done {
        self.did(format!("write {text}"))
    }
    fn key(&self, chord: &Chord) -> Done {
        self.did(format!("key {:?}", chord.key))
    }
    fn handle(&self, id: isize, handling: Handling) -> Done {
        self.0.goes_in_front(handling == Handling::Front);
        self.did(format!("{handling:?} {id}"))
    }
    fn open(&self, _: &str) -> Done<String> {
        Err(Trouble("not opened".into()))
    }
    fn give_way(&self) {}
    fn watch(&self, watching: bool) {
        let _ = self.did(format!("watch {watching}"));
    }
    fn hands(&self) -> Hands {
        Hands::default()
    }
    fn stopped(&self) -> bool {
        lock(&self.0.0).escaped
    }
}

const FIELD: Point = Point { x: 450, y: 10 };

/// A window at 100,200 of the desktop, with a button, a field and a list.
fn a_window() -> (Pretend, Arc<Behind>, Book) {
    let window = Pretend::default();
    let at = |mut one: Element| {
        one.area = moved(one.area, Point { x: 100, y: 200 });
        one
    };
    let book = {
        let mut of = lock(&window.0);
        of.frames = vec![frame(7, "Registration", (100, 200, 800, 600))];
        of.elements = vec![
            at(element("button", "Next", 0, 0)),
            at(element("button", "Send", 200, 0)),
            at(element("field", "Name", 400, 0)),
            at(element("list box", "Activity", 600, 0)),
        ];
        of.book.clone()
    };
    let behind = Arc::new(Behind::new(Box::new(window.clone()), Arc::new(Whole(window.clone()))));
    (window, behind, book)
}

fn done(book: &Book) -> Vec<String> {
    std::mem::take(&mut lock(book))
}

fn chord(said: &str) -> Chord {
    Chord::read(said).expect(said)
}

fn click(at: Point, behind: &Behind) -> Done {
    behind.press(at, Button::Left, 1, &[])
}

#[test]
fn places_are_counted_from_the_corner_of_the_window() {
    let (window, behind, book) = a_window();
    assert_eq!(behind.displays()[0].area, Area { x: 0, y: 0, width: 800, height: 600 });
    assert_eq!(behind.elements(7, behind.displays()[0].area)[2].area.middle(), FIELD);
    click(FIELD, &behind).expect("pressed");
    // The user moves it: what was seen is still where it was seen.
    {
        let mut of = lock(&window.0);
        of.frames[0].area.x = 1000;
        of.elements.iter_mut().for_each(|one| one.area.x += 900);
    }
    click(FIELD, &behind).expect("pressed");
    assert_eq!(done(&book), ["behind: press 550,210 x1", "behind: press 1450,210 x1"]);
    assert_eq!(behind.element_at(FIELD).expect("there").name, "Name");
}

#[test]
fn what_the_window_asks_is_seen_over_it() {
    let (window, behind, _) = a_window();
    // One that goes beyond it on the left.
    lock(&window.0).frames.insert(0, frame(9, "Keep the changes?", (50, 300, 200, 100)));
    let area = behind.displays()[0].area;
    assert_eq!(area, Area { x: -50, y: 0, width: 850, height: 600 });
    let pixels = behind.pixels(area).expect("seen");
    let at = |x: i32, y: i32| pixels.bytes[((y * 850 + x + 50) * 4) as usize];
    assert_eq!([at(0, 0), at(-50, 100), at(149, 199), at(150, 199), at(-50, 0)], [7, 9, 9, 7, 0]);
    assert_eq!(behind.frames()[0].title, "Keep the changes?");
    // A part of it is what is there.
    let part = behind.pixels(Area { x: 140, y: 150, width: 20, height: 1 }).expect("seen");
    assert_eq!([part.bytes[0], part.bytes[19 * 4]], [9, 7]);
}

#[test]
fn a_field_is_written_over_at_once() {
    let (_, behind, book) = a_window();
    let all = Chord { held: vec![COMMAND], key: Key::Writes('a') };
    click(FIELD, &behind).expect("pressed");
    behind.key(&all).expect("chosen");
    for piece in ["Milo ", "Arden"] {
        behind.write(piece).expect("written");
    }
    assert_eq!(done(&book)[1..], ["behind: set Milo ", "behind: write Arden"]);
    behind.key(&all).expect("chosen");
    behind.key(&chord("backspace")).expect("emptied");
    assert_eq!(done(&book), ["behind: set "]);
}

#[test]
fn a_list_takes_its_choice_and_nothing_else_is_pressed() {
    let (_, behind, book) = a_window();
    click(Point { x: 650, y: 10 }, &behind).expect("pressed");
    behind.write("Swimming, Wednesday").expect("chosen");
    behind.key(&chord("enter")).expect("nothing");
    assert_eq!(done(&book)[1..], ["behind: choose Swimming, Wednesday"]);
    behind.key(&chord("enter")).expect("pressed");
    assert_eq!(done(&book), ["behind: key [] Enter"]);
}

#[test]
fn what_the_user_copied_is_left_alone() {
    let (_, behind, book) = a_window();
    for keys in ["ctrl+insert", "shift+insert", "shift+delete"] {
        assert!(behind.key(&chord(keys)).is_err(), "{keys}");
    }
    for letter in ['c', 'x', 'v'] {
        let chord = Chord { held: vec![COMMAND], key: Key::Writes(letter) };
        assert!(behind.key(&chord).is_err(), "{letter}");
    }
    assert_eq!(done(&book), Vec::<String>::new());
}

#[test]
fn what_needs_the_front_is_done_by_hand_once_the_window_comes_up() {
    let (window, behind, book) = a_window();
    let at = Point { x: 50, y: 10 };
    let right = |behind: &Behind| behind.press(at, Button::Right, 1, &[]);
    assert_eq!(right(&behind), Err(Trouble(NEEDS_FRONT.into())));
    assert_eq!(behind.drag(at, FIELD, &|| true), Err(Trouble::needs_front()));
    assert_eq!(behind.hover(at), Err(Trouble::needs_front()));
    assert_eq!(behind.handle(7, Handling::Front), Err(Trouble::needs_front()));
    assert_eq!(done(&book), Vec::<String>::new());

    lock(&window.0).escaped = true;
    assert!(!behind.stopped());
    behind.watch(true);
    behind.comes_up().expect("in front");
    right(&behind).expect("pressed");
    // Their hands and Escape count there, as they do in front.
    assert!(behind.stopped() && !behind.gives_way());
    assert_eq!(done(&book), ["by hand: Front 7", "by hand: watch true", "by hand: press 150,210"]);

    // They go back to their own window.
    window.goes_in_front(false);
    assert!(right(&behind).is_err() && !behind.stopped());
    click(at, &behind).expect("pressed");
    assert_eq!(done(&book), ["by hand: watch false", "behind: press 150,210 x1"]);
}

#[test]
fn the_window_is_shown_small_and_what_a_question_is_about_closer() {
    let (_, behind, _) = a_window();
    let small = behind.small(200, 200).expect("seen");
    assert_eq!((small.width, small.height), (200, 150));
    assert_eq!(small.bytes[..4], [7, 7, 7, 255]);
    behind.element_at(FIELD);
    let about = behind.about(300, 100).expect("seen");
    // Not beyond the window, whose corner is near.
    assert_eq!((about.width, about.height), (300, 100));
}

struct Tried {
    window: Pretend,
    book: Book,
    doer: Doer,
    happened: Receiver<Happened>,
}

/// The doer, at work in it.
fn at_work() -> Tried {
    let (window, behind, book) = a_window();
    started(window, behind, book)
}

fn started(window: Pretend, behind: Arc<Behind>, book: Book) -> Tried {
    let (tell, happened) = channel();
    let doer = Doer::start(behind, move |what| {
        let _ = tell.send(what);
    })
    .expect("started");
    doer.manners(Manners {
        pace: Pace::Fast,
        ..Manners::default()
    });
    doer.begin(Request::default());
    doer.look();
    let tried = Tried { window, book, doer, happened };
    tried.until(|what| matches!(what, Happened::Seen(seen) if seen.is_ok()));
    tried
}

impl Tried {
    fn until(&self, wanted: impl Fn(&Happened) -> bool) -> Happened {
        loop {
            let what = self.happened.recv_timeout(Duration::from_secs(8)).expect("it happens");
            if wanted(&what) {
                return what;
            }
        }
    }

    fn write(&self, message: &str) {
        let mut splitter = Splitter::default();
        let mut parts = splitter.push(message);
        parts.extend(splitter.finish());
        for part in parts {
            if let Part::Do(step) = part {
                self.doer.step(step);
            }
        }
        self.doer.finish();
    }

    fn outcome(&self) -> Outcome {
        match self.until(|what| matches!(what, Happened::Finished(_))) {
            Happened::Finished(outcome) => *outcome,
            _ => unreachable!(),
        }
    }
}

#[test]
fn the_doer_fills_a_form_in_behind_and_asks_before_it_is_sent() {
    let tried = at_work();
    tried.write("/set #3 \"Milo Arden\"\n/set #4 \"Swimming\"\n/click #2\n/done");
    let asked = tried.until(|what| matches!(what, Happened::Asks(_)));
    assert_eq!(asked, Happened::Asks(Question::Press("Send".into(), "chrome".into())));
    assert_eq!(
        done(&tried.book),
        [
            "behind: press 550,210 x1",
            "behind: set Milo Arden",
            "behind: press 750,210 x1",
            "behind: choose Swimming",
        ]
    );
    tried.doer.answer(true);
    assert_eq!(tried.outcome().next, None);
    assert_eq!(done(&tried.book), ["behind: press 350,210 x1"]);
}

#[test]
fn it_lets_go_while_the_user_is_in_the_window_and_looks_again_after() {
    let tried = at_work();
    tried.window.goes_in_front(true);
    tried.write("/click #1\n/done");
    tried.until(|what| *what == Happened::Yielding(true));
    std::thread::sleep(Duration::from_millis(900));
    assert_eq!(done(&tried.book), Vec::<String>::new());
    tried.window.goes_in_front(false);
    tried.until(|what| *what == Happened::Yielding(false));
    assert_eq!(tried.outcome().next, None);
    assert_eq!(done(&tried.book), ["behind: press 150,210 x1"]);

    // They come and go between two steps: it isn't the window it was.
    tried.write("/click #1\n/wait 1\n/click #1\n/done");
    tried.until(|what| *what == Happened::Pressed);
    std::thread::sleep(Duration::from_millis(100));
    tried.window.goes_in_front(true);
    tried.until(|what| *what == Happened::Yielding(true));
    tried.window.goes_in_front(false);
    let (told, _) = tried.outcome().next.expect("told");
    assert!(told.contains("the user pressed something themselves meanwhile"), "{told}");
    assert_eq!(done(&tried.book), ["behind: press 150,210 x1"]);
}

#[test]
fn the_window_comes_up_only_once_the_user_lets_it() {
    let tried = at_work();
    lock(&tried.window.0).refuses = Some("set");
    let front = Happened::Asks(Question::Front("Registration".into()));
    tried.write("/set #3 \"Milo\"\n/click #1\n/done");
    assert_eq!(tried.until(|what| matches!(what, Happened::Asks(_))), front);
    assert_eq!(done(&tried.book), ["behind: press 550,210 x1"]);
    tried.doer.answer(false);
    let (told, _) = tried.outcome().next.expect("told");
    assert!(told.contains("the user keeps it behind for now"), "{told}");
    assert!(told.contains("Nor what came after it"), "{told}");
    assert_eq!(done(&tried.book), Vec::<String>::new());

    // The field was only pressed from behind: it is pressed again.
    tried.write("/set #3 \"Milo\"\n/click #1\n/done");
    assert_eq!(tried.until(|what| matches!(what, Happened::Asks(_))), front);
    tried.doer.answer(true);
    assert_eq!(tried.outcome().next, None);
    assert_eq!(
        done(&tried.book),
        [
            "behind: press 550,210 x1",
            "by hand: Front 7",
            "by hand: watch true",
            "by hand: press 550,210",
            "by hand: key Writes('a')",
            "by hand: write Milo",
            "by hand: press 150,210",
        ]
    );
}

#[test]
fn the_keys_already_pressed_are_not_pressed_twice() {
    let tried = at_work();
    lock(&tried.window.0).refuses = Some("key [] Enter");
    tried.write("/key tab tab enter\n/done");
    tried.until(|what| matches!(what, Happened::Asks(Question::Front(_))));
    tried.doer.answer(true);
    assert_eq!(tried.outcome().next, None);
    assert_eq!(
        done(&tried.book),
        [
            "behind: key [] Tab",
            "behind: key [] Tab",
            "by hand: Front 7",
            "by hand: watch true",
            "by hand: key Enter",
        ]
    );
}

#[test]
fn a_button_without_a_name_is_asked_about_beside_a_total_there_too() {
    let (window, behind, book) = a_window();
    let at = |mut one: Element| {
        one.area = moved(one.area, Point { x: 100, y: 200 });
        one
    };
    lock(&window.0).elements = vec![
        at(element("text", "Total $49.99", 0, 0)),
        at(element("button", "", 0, 40)),
        at(element("button", "Help", 600, 500)),
    ];
    let tried = started(window, behind, book);
    // One without a name has no number: the agent goes by what it sees.
    tried.write("/click 50,50\n/done");
    let asked = tried.until(|what| matches!(what, Happened::Asks(_)));
    assert_eq!(asked, Happened::Asks(Question::Beside("Total $49.99".into(), "chrome".into())));
    assert_eq!(done(&tried.book), Vec::<String>::new());
    tried.doer.answer(false);
    assert!(tried.outcome().next.is_some());
    assert_eq!(done(&tried.book), Vec::<String>::new());
    tried.write("/click 650,510\n/done");
    assert_eq!(tried.outcome().next, None);
    assert_eq!(done(&tried.book), ["behind: press 750,710 x1"]);
}

#[test]
fn a_page_says_that_it_sleeps_with_the_screen_and_nothing_is_done_in_it() {
    let tried = at_work();
    lock(&tried.window.0).asleep = true;
    tried.write("/click #1\n/set #3 \"Milo\"\n/done");
    let (told, _) = tried.outcome().next.expect("told");
    assert!(told.contains(&format!("/click #1 wasn't done: {SCREEN_OFF}")), "{told}");
    assert!(told.contains(&format!("Little of it answers: {SCREEN_OFF}.")), "{told}");
    assert_eq!(done(&tried.book), Vec::<String>::new());

    // It is taken up again as it was, once the screen is on.
    lock(&tried.window.0).asleep = false;
    tried.write("/click #1\n/done");
    assert_eq!(tried.outcome().next, None);
    assert_eq!(done(&tried.book), ["behind: press 150,210 x1"]);
}

#[test]
fn the_screen_is_kept_on_until_the_work_is_over() {
    static KEPT: Mutex<(usize, usize)> = Mutex::new((0, 0));
    struct Kept;
    impl Drop for Kept {
        fn drop(&mut self) {
            lock(&KEPT).1 += 1;
        }
    }
    let kept = |times: (usize, usize)| {
        let until = std::time::Instant::now() + Duration::from_secs(5);
        while *lock(&KEPT) != times {
            assert!(std::time::Instant::now() < until, "{:?}", lock(&KEPT));
            std::thread::sleep(Duration::from_millis(5));
        }
    };
    let keep = || {
        lock(&KEPT).0 += 1;
        Some(Kept)
    };
    let lamp = Lamp::default();
    lamp.stays(keep);
    kept((1, 0));
    // Asked again, it is the same.
    lamp.stays(keep);
    lamp.stays(keep);
    drop(lamp);
    kept((1, 1));
}

#[test]
fn nothing_more_is_asked_of_the_user_from_behind() {
    let (window, behind, _) = a_window();
    assert_eq!((behind.lets(Need::Acting), behind.lets(Need::Screen)), (Lets::Yes, Lets::Yes));
    lock(&window.0).allowed.screen = Lets::NotYet;
    // It goes by the words: the application would start again in its middle.
    assert_eq!((behind.lets(Need::Acting), behind.lets(Need::Screen)), (Lets::Yes, Lets::No));
}

#[test]
fn what_the_user_keeps_private_is_so_behind_too() {
    let (window, behind, book) = a_window();
    let machine = Discreet::new(behind, Arc::new(Whole(window.clone())));
    let area = machine.displays()[0].area;
    let save = Point { x: 50, y: 10 };
    assert_eq!(machine.frames()[0].title, "Registration");
    assert!(machine.press(save, Button::Left, 1, &[]).is_ok());
    done(&book);

    // The user goes to another page in it, or it asks for a password there.
    lock(&window.0).frames[0].title = "Registration - Incognito".into();
    lock(&window.0).asleep = true;
    assert_eq!(machine.frames()[0].title, NAMELESS);
    assert!(machine.elements(7, area).is_empty());
    assert!(machine.pixels(area).expect("seen").bytes.iter().all(|byte| matches!(byte, 128 | 255)));
    assert!(machine.press(save, Button::Left, 1, &[]).is_err());
    assert!(machine.write("Milo").is_err());
    assert_eq!(done(&book), Vec::<String>::new());

    // It is still told that it sleeps, and still comes up.
    assert_eq!(machine.silent(), Some(Trouble(SCREEN_OFF.into())));
    lock(&window.0).asleep = false;
    window.goes_in_front(true);
    assert!(machine.comes_up().is_ok());
    assert!(done(&book).contains(&"by hand: Front 7".into()));
}
