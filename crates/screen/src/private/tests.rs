use super::*;
use std::{collections::HashMap, sync::Mutex};

/// A desktop of these windows, the front first, each of its own colour. What
/// is done there is kept.
#[derive(Default)]
struct Desktop {
    stack: Vec<Stacked>,
    minimised: Vec<Frame>,
    /// What the browsers' windows tell, by their number.
    pages: HashMap<isize, Page>,
    done: Mutex<Vec<&'static str>>,
}

const WHOLE: Area = Area { x: 0, y: 0, width: 400, height: 300 };

fn area(x: i32, y: i32, width: i32, height: i32) -> Area {
    Area { x, y, width, height }
}

fn window(id: isize, title: &str, program: &str, area: Area) -> Stacked {
    let frame = Frame { id, title: title.into(), program: program.into(), area, minimised: false };
    Stacked { frame, of: id, process: id as u32, solid: true, previews: false }
}

impl Desktop {
    fn does(&self, what: &'static str) -> Done {
        self.done.lock().expect("not poisoned").push(what);
        Ok(())
    }
}

impl Machine for Desktop {
    fn displays(&self) -> Vec<Display> {
        vec![Display { area: WHOLE, scale: 1. }]
    }
    fn pixels(&self, area: Area) -> Done<Pixels> {
        let mut bytes = Vec::new();
        for y in area.y..area.y + area.height {
            for x in area.x..area.x + area.width {
                let at = self.stack.iter().find(|one| one.solid && one.frame.area.has(Point { x, y }));
                bytes.extend([at.map_or(0, |one| one.frame.id as u8); 4]);
            }
        }
        Ok(Pixels { width: area.width as u32, height: area.height as u32, bytes })
    }
    fn pointer(&self) -> Point {
        Point::default()
    }
    fn frames(&self) -> Vec<Frame> {
        let titled = self.stack.iter().filter(|one| !one.frame.title.is_empty());
        titled.map(|one| one.frame.clone()).chain(self.minimised.clone()).collect()
    }
    fn stack(&self) -> Vec<Stacked> {
        self.stack.clone()
    }
    fn page(&self, frame: &Frame, address: bool) -> Option<Page> {
        let page = self.pages.get(&frame.id)?.clone();
        Some(Page { address: page.address.filter(|_| address), ..page })
    }
    fn elements(&self, id: isize, area: Area) -> Vec<Element> {
        vec![Element { role: "field", name: format!("in {id}"), value: String::new(), area, enabled: true }]
    }
    fn text(&self, id: isize) -> String {
        format!("text of {id}")
    }
    fn element_at(&self, at: Point) -> Option<Element> {
        let found = self.stack.iter().find(|one| one.frame.area.has(at))?;
        self.elements(found.frame.id, found.frame.area).pop()
    }
    fn focused(&self) -> Option<Element> {
        self.elements(self.stack.first()?.frame.id, WHOLE).pop()
    }
    fn press(&self, _: Point, _: Button, _: u8, _: &[Modifier]) -> Done {
        self.does("press")
    }
    fn hover(&self, _: Point) -> Done {
        self.does("hover")
    }
    fn drag(&self, _: Point, _: Point, _: &dyn Fn() -> bool) -> Done {
        self.does("drag")
    }
    fn scroll(&self, _: Point, _: i32, _: i32, _: &dyn Fn() -> bool) -> Done {
        self.does("scroll")
    }
    fn write(&self, _: &str) -> Done {
        self.does("write")
    }
    fn key(&self, _: &Chord) -> Done {
        self.does("key")
    }
    fn handle(&self, _: isize, _: Handling) -> Done {
        self.does("handle")
    }
    fn open(&self, _: &str) -> Done<String> {
        Ok(String::new())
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

fn discreet(desktop: Desktop, words: &[&str]) -> (Discreet, Arc<Desktop>) {
    let desktop = Arc::new(desktop);
    let words = words.iter().map(|word| word.to_string()).collect();
    let discreet = Discreet { machine: desktop.clone(), knows: desktop.clone(), words: Arc::new(RwLock::new(words)) };
    (discreet, desktop)
}

/// Whether a window so called is private, a browser's telling `page`.
fn is(title: &str, program: &str, page: Option<Page>, words: &[&str]) -> bool {
    let pages = page.map(|page| (1, page)).into_iter().collect();
    let desktop = Desktop { stack: vec![window(1, title, program, WHOLE)], pages, ..Desktop::default() };
    discreet(desktop, words).0.frames()[0].title == NAMELESS
}

fn usual(address: Option<&str>) -> Option<Page> {
    Some(Page { apart: Some(false), address: address.map(str::to_string) })
}

#[test]
fn password_managers_are_never_looked_at() {
    for (title, program) in [
        ("1Password", "1Password"),
        ("All Items - Bitwarden", "Bitwarden"),
        ("home.kdbx - KeePassXC", "KeePassXC"),
        ("home.kdbx [Locked] - KeePass", "KeePass"),
        ("Bitwarden", "ApplicationFrameHost"),
        ("Trousseaux d’accès", "Trousseaux d’accès"),
        ("Passwords", "Passwords"),
    ] {
        assert!(is(title, program, None, &[]), "{title}");
    }
    for title in [
        "Vaults | Bitwarden Web vault - Google Chrome",
        "1Password - Google Chrome",
        "Google Password Manager - Google Chrome",
        "Gestionnaire de mots de passe de Google - Google Chrome",
    ] {
        assert!(is(title, "chrome", usual(None), &[]), "{title}");
    }
    for (title, program) in [
        ("Bitwarden - Files", "explorer"),
        ("Secrets of the sea - Notes", "notes"),
        ("The fault in our stars - Google Chrome", "chrome"),
        ("How safe is Bitwarden? - The Paper - Google Chrome", "chrome"),
    ] {
        assert!(!is(title, program, usual(None), &[]), "{title}");
    }
}

#[test]
fn private_browsing_is_never_looked_at_nor_what_doesn_t_say() {
    assert!(is("My page - [InPrivate] - Microsoft\u{200b} Edge", "msedge", usual(None), &[]));
    assert!(is("My page — Mozilla Firefox Private Browsing", "firefox", usual(None), &[]));
    assert!(is("My page — Navigation privée de Mozilla Firefox", "firefox", usual(None), &[]));
    assert!(is("My page — Mozilla Firefox (Privat)", "firefox", None, &[]));
    assert!(is("My page - Google Chrome (Incognito)", "Google Chrome", None, &[]));
    for title in ["My page — Mozilla Firefox", "Mozilla Firefox", "Firefox at 20 — The Paper — Mozilla Firefox"] {
        assert!(!is(title, "firefox", usual(None), &[]), "{title}");
    }
    let page = |apart| Some(Page { apart, address: None });
    assert!(is("My page - Google Chrome", "chrome", page(Some(true)), &[]));
    // It didn't answer.
    assert!(is("My page - Google Chrome", "chrome", page(None), &[]));
    assert!(!is("My page - Google Chrome", "chrome", page(Some(false)), &[]));
}

#[test]
fn what_a_browser_asks_is_as_private_as_the_window_it_is_of() {
    let titles = |apart| {
        let asks = Stacked { of: 2, ..window(1, "Restore pages?", "chrome", area(0, 0, 50, 50)) };
        let stack = vec![asks, window(2, "My page - Google Chrome", "chrome", WHOLE)];
        let pages = [(1, Page::default()), (2, Page { apart: Some(apart), address: None })].into();
        let (discreet, _) = discreet(Desktop { stack, pages, ..Desktop::default() }, &[]);
        discreet.frames().into_iter().map(|frame| frame.title).collect::<Vec<_>>()
    };
    assert_eq!(titles(false), ["Restore pages?", "My page - Google Chrome"]);
    assert_eq!(titles(true), [NAMELESS]);
}

#[test]
fn what_the_user_said_not_to_look_at_isn_t() {
    assert!(is("My Bank - Accounts - Google Chrome", "chrome", usual(None), &["my bank"]));
    assert!(is("Sam", "WhatsApp.Root", None, &["whatsapp"]));
    assert!(is("Accueil – Ma banque", "app", None, &["Ma Banque"]));
    assert!(!is("Notes", "notepad", None, &["my bank", "", "  "]));
    // A short word is one by itself.
    assert!(is("HR - Files", "explorer", None, &["hr"]) && !is("Three - Files", "explorer", None, &["hr"]));
    // A site, whatever its page is called.
    let site = |address| is("Accounts - Google Chrome", "chrome", usual(address), &["mybank.com"]);
    assert!(site(Some("mybank.com/accounts?n=1")) && site(Some("https://www.mybank.com")) && site(Some("app.mybank.com")));
    assert!(!site(Some("notmybank.com")) && !site(Some("example.org/mybank.com")));
    // Its address is out of sight, and may be that one.
    assert!(site(None));
}

#[test]
fn a_private_window_is_a_grey_square_without_a_name_words_or_presses() {
    let desktop = Desktop {
        stack: vec![
            window(1, "Notes", "notes", area(0, 0, 200, 200)),
            window(2, "Bitwarden", "Bitwarden", area(100, 100, 200, 200)),
            window(3, "Mail", "mail", area(0, 0, 400, 300)),
        ],
        minimised: vec![Frame { minimised: true, ..window(4, "KeePass", "KeePass", WHOLE).frame }],
        ..Desktop::default()
    };
    let (discreet, desktop) = discreet(desktop, &[]);
    assert_eq!(discreet.frames().iter().map(|frame| frame.title.as_str()).collect::<Vec<_>>(), ["Notes", "Mail"]);
    let pixels = discreet.pixels(WHOLE).expect("a picture");
    let at = |x: usize, y: usize| pixels.bytes[(y * 400 + x) * 4];
    // The part that can be seen, and not what is over it.
    assert_eq!((at(150, 150), at(250, 250), at(350, 50)), (1, 128, 3));
    // It shows through the round corner of what is over it.
    assert_eq!((at(198, 198), at(198, 150)), (128, 1));
    // A part of the screen that begins elsewhere.
    let part = discreet.pixels(area(250, 50, 100, 100)).expect("a picture");
    let at = |x: usize, y: usize| part.bytes[(y * 100 + x) * 4];
    assert_eq!((at(10, 10), at(10, 60), at(60, 60)), (3, 128, 3));

    assert_eq!((discreet.elements(2, WHOLE), discreet.text(2)), (vec![], String::new()));
    assert!(discreet.elements(1, WHOLE).len() == 1 && discreet.text(1) == "text of 1");
    let (there, over) = (Point { x: 250, y: 250 }, Point { x: 150, y: 150 });
    let press = |at| discreet.press(at, Button::Left, 1, &[]);
    assert_eq!(press(there), refused());
    assert_eq!((discreet.hover(there), discreet.scroll(there, 0, 1, &|| true)), (refused(), refused()));
    assert_eq!(discreet.drag(over, there, &|| true), refused());
    assert_eq!(discreet.handle(2, Handling::Close), refused());
    assert_eq!(discreet.element_at(there), None);
    assert!(desktop.done.lock().expect("not poisoned").is_empty());
    // Elsewhere, everything is as usual.
    assert_eq!((press(over), discreet.write("a")), (Ok(()), Ok(())));
    assert_eq!(discreet.element_at(over).expect("it is there").name, "in 1");
}

#[test]
fn a_private_window_in_front_is_told_of_without_its_name_and_takes_no_key() {
    let stack = vec![window(1, "Bitwarden", "Bitwarden", area(0, 0, 200, 200)), window(2, "Mail", "mail", WHOLE)];
    let (discreet, desktop) = discreet(Desktop { stack, ..Desktop::default() }, &[]);
    let frames = discreet.frames();
    assert_eq!((frames[0].title.as_str(), frames[0].program.as_str(), frames[0].id), (NAMELESS, "", 1));
    assert_eq!(frames[1].title, "Mail");
    let chord = Chord::read("ctrl+c").expect("a key");
    assert_eq!((discreet.write("a"), discreet.key(&chord), discreet.focused()), (refused(), refused(), None));
    assert!(desktop.done.lock().expect("not poisoned").is_empty());
    // The user asks for it: it is brought, and stays grey.
    assert_eq!(discreet.handle(1, Handling::Front), Ok(()));
}

#[test]
fn what_belongs_to_a_private_window_is_too_and_so_is_what_shows_it_in_small() {
    let menu = |id, of, process| Stacked { of, process, ..window(id, "", "", area(300, 200, 20, 20)) };
    let small = Stacked { previews: true, solid: false, ..window(9, "", "", area(0, 0, 100, 50)) };
    let grey = |stack: Vec<Stacked>, minimised: Vec<Frame>, x: usize, y: usize| {
        let (discreet, _) = discreet(Desktop { stack, minimised, ..Desktop::default() }, &[]);
        discreet.pixels(WHOLE).expect("a picture").bytes[(y * 400 + x) * 4] == 128
    };
    let private = || window(2, "KeePass", "KeePass", area(0, 100, 50, 50));
    let mail = || window(3, "Mail", "mail", WHOLE);
    // Its own menu, one of the same program that says nothing of whose it is,
    // and another's.
    assert!(grey(vec![menu(7, 2, 5), private(), mail()], vec![], 310, 210));
    assert!(grey(vec![menu(7, 7, 2), private(), mail()], vec![], 310, 210));
    assert!(!grey(vec![menu(7, 3, 2), private(), mail()], vec![], 310, 210));
    assert!(grey(vec![small.clone(), private(), mail()], vec![], 50, 20));
    assert!(grey(vec![small.clone(), mail()], vec![Frame { minimised: true, ..private().frame }], 50, 20));
    assert!(!grey(vec![small, mail()], vec![], 50, 20));
    // Nothing is sure to be hidden by what can be seen through.
    let glass = Stacked { solid: false, ..window(8, "Console", "console", WHOLE) };
    assert!(grey(vec![glass, private(), mail()], vec![], 20, 120));
}

#[test]
fn what_isn_t_to_be_looked_at_is_kept_by_the_name_the_user_knows() {
    let named = |title: &str, program: &str, address: Option<&str>| {
        let pages = usual(address).map(|page| (1, page)).into_iter().collect();
        let desktop = Desktop { stack: vec![window(1, title, program, WHOLE)], pages, ..Desktop::default() };
        let (discreet, _) = discreet(desktop, &[]);
        let rule = rule(&discreet, &discreet.frames()[0]);
        // It is private from then on.
        if let Some(rule) = &rule {
            assert!(is(title, program, usual(address), &[rule]), "{rule}");
        }
        rule.unwrap_or_default()
    };
    assert_eq!(named("Accounts - Google Chrome", "chrome", Some("https://www.mybank.com/a")), "mybank.com");
    assert_eq!(named("Accounts | My bank - Google Chrome", "chrome", None), "My bank");
    assert_eq!(named("My bank - Google Chrome \u{2013} Mina", "chrome", None), "My bank");
    assert_eq!(named("My bank - Profile 1 \u{2013} Microsoft\u{200b} Edge", "msedge", None), "My bank");
    assert_eq!(named("general - Acme - Slack", "slack", None), "Slack");
    assert_eq!(named("Letter.docx - Word", "WINWORD", None), "Word");
    assert_eq!(named("Someone - A song", "Spotify", None), "Spotify");
    assert_eq!(named("Photos", "ApplicationFrameHost", None), "Photos");
    assert_eq!(named("Bitwarden", "Bitwarden", None), "");
}

/// What this computer's own windows are, and how long it takes to tell: for a
/// desktop with browsers on it, some of them in private browsing.
#[test]
#[ignore = "looks at the windows of the desktop it runs on"]
#[cfg(windows)]
fn the_windows_of_this_computer() {
    let machine: Arc<dyn Machine> = Arc::new(crate::windows::Computer::new());
    let discreet = Discreet::new(machine.clone(), machine.clone());
    for sites in [vec![], vec!["mybank.com".to_string()]] {
        keep(&sites);
        println!("kept: {sites:?}");
        for time in 0..3 {
            let start = std::time::Instant::now();
            let judged = discreet.judged();
            println!("{} windows judged in {:?}", judged.0.len(), start.elapsed());
            if time == 2 {
                for (one, private) in &judged.0 {
                    let Stacked { frame, of, process, solid, previews } = one;
                    println!("{private} {} {:?} {:?} of {of} {process} {solid} {previews} {:?} {:?} rule {:?}",
                        frame.id, frame.title, frame.program, frame.area, discreet.page(frame, true), rule(&discreet, frame));
                    println!("   {}", crate::windows::style(frame.id));
                }
            }
        }
    }
    println!("seen: {:?}", discreet.frames().iter().map(|frame| &frame.title).collect::<Vec<_>>());
    let start = std::time::Instant::now();
    let main = discreet.displays()[0].area;
    println!("a picture: {:?} in {:?}", discreet.pixels(main).map(|pixels| pixels.bytes.len()), start.elapsed());
}
