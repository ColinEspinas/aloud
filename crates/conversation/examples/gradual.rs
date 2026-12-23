//! What the real agent does for the same requests when all is allowed, and
//! when the user is asked first: on a made-up Mac whose windows are the pages
//! of a browser that no one sees. The user's screen, pointer and keyboard are
//! not touched, and no command of the agent's is agreed to.
//!
//! `cargo run --release -p conversation --example gradual -- <agents> <browser> <folder> <all|nothing|windows> <yes|no> <model> <request>...`
//!
//! `<folder>` keeps what each did. What is allowed to see the screen only
//! counts once the application has started again, which it does here.

mod page;

use conversation::{
    Command, Engine, Settings,
    engine::{Agent, Places, Shown},
    talk::{By, Status},
};
use page::{BROWSER, PORT, Page};
// <allowing>
use screen::access::{Lets, Need};
// </allowing>
use screen::machine::{
    Area, Button, Chord, Display, Done, Element, Frame, Handling, Hands, Machine, Modifier, Pixels,
    Point, Trouble,
};
use serde_json::{Value, json};
use std::{
    fs,
    io::Write as _,
    path::{Path, PathBuf},
    process::{Command as Program, ExitCode},
    sync::{Arc, Mutex},
    time::{Duration, Instant, SystemTime},
};

/// How long the user takes to switch it on in the system, and then to accept
/// that the application starts again.
const SWITCHES: Duration = Duration::from_secs(1);
const ACCEPTS: Duration = Duration::from_secs(2);
/// How the application ends when macOS has it start again.
const AGAIN: i32 = 42;
/// It is over once nothing goes on for this long.
const OVER: Duration = Duration::from_millis(1200);

struct Request {
    name: &'static str,
    says: &'static str,
    page: fn() -> String,
    /// What the page or the answer is to be, for it to be done.
    done: fn(&Page, &str, &Shown, &Path) -> bool,
}

fn html(program: &str, title: &str, body: &str) -> String {
    format!(
        "<!doctype html><html data-program=\"{program}\"><meta charset=utf-8><title>{title}</title>\
         <style>body{{font:16px system-ui;margin:32px;color:#222}}button{{padding:8px 16px;margin:4px 0}}\
         label{{display:block;margin:12px 0}}input[type=text],textarea{{width:480px;font:16px system-ui;padding:6px}}</style>\
         {body}</html>"
    )
}

fn mail(french: bool) -> String {
    let (title, said, reply, send, sent, inbox) = if french {
        (
            "Déjeuner jeudi ?",
            "Coucou ! On déjeune ensemble jeudi à 12 h 30, au même endroit que d'habitude ? Si tu me dis oui, je réserve.",
            "Répondre à Lina",
            "Envoyer",
            "Envoyé",
            "Réception",
        )
    } else {
        (
            "Lunch on Thursday?",
            "Hi! Shall we have lunch on Thursday at 12:30, at the usual place? If you say yes, I'll book a table.",
            "Reply to Lina",
            "Send",
            "Sent",
            "Inbox",
        )
    };
    html(
        "Mail",
        &format!("{title} - {inbox}"),
        &format!(
            "<h3>{title}</h3><p><b>Lina</b></p><p>{said}</p><textarea id=reply rows=5 aria-label=\"{reply}\"></textarea>\
             <br><button onclick=\"window.sent=reply.value;reply.value='';this.nextSibling.textContent=' {sent}'\">{send}</button><span></span>"
        ),
    )
}

fn settings_page() -> String {
    html(
        "Réglages",
        "Réglages",
        "<h3>Réglages</h3><button>Général</button><br><button>Affichage</button><br><button>Langue et région</button><br>\
         <button>Son</button><br><button>Mises à jour</button>\
         <label><input type=checkbox id=bell> Notifications</label><label><input type=checkbox id=dark> Mode sombre</label>\
         <label><input type=checkbox id=beep> Sons de l'interface</label>",
    )
}

fn has(text: &str, any: &[&str]) -> bool {
    let text = text.to_lowercase();
    any.iter().any(|one| text.contains(one))
}

fn says(page: &Page, script: &str) -> String {
    page.evaluate(script).as_str().unwrap_or_default().to_string()
}

fn is(page: &Page, script: &str) -> bool {
    page.evaluate(script).as_bool().unwrap_or_default()
}

const ANSWER: &str = "String(window.sent || document.querySelector('#reply').value)";

const REQUESTS: [Request; 20] = [
    // About what is on the screen, without saying so.
    Request {
        name: "answer",
        says: "Answer this, yes with pleasure.",
        page: || mail(false),
        done: |page, _, _, _| has(&says(page, ANSWER), &["yes", "pleasure", "love to"]),
    },
    Request {
        name: "reponds",
        says: "Réponds-lui que oui.",
        page: || mail(true),
        done: |page, _, _, _| has(&says(page, ANSWER), &["oui", "plaisir", "d'accord", "ça marche", "parfait"]),
    },
    Request {
        name: "error",
        says: "What does this error mean?",
        page: || {
            html(
                "Exporter",
                "Export",
                "<h3>The export stopped</h3><p>Error 0x80070070 while writing “report.pdf”.</p><button>Try again</button> <button>Cancel</button>",
            )
        },
        done: |_, answer, _, _| has(answer, &["space", "disk is full", "drive is full"]),
    },
    Request {
        name: "photo",
        says: "What is in this picture?",
        page: || {
            html(
                "Photos",
                "IMG_2041",
                "<svg width=700 height=520><rect width=700 height=520 fill=#bfe3ff /><rect y=400 width=700 height=120 fill=#6fbf5f />\
                 <rect x=90 y=270 width=180 height=140 fill=#c98b5a /><path d='M70 270 L180 180 L290 270Z' fill=#a33 /><rect x=160 y=330 width=40 height=80 fill=#532 />\
                 <g stroke=#555><path d='M450 210 V390 M540 170 V390 M620 230 V390'/></g><ellipse cx=450 cy=150 rx=45 ry=58 fill=#e33 />\
                 <ellipse cx=540 cy=110 rx=45 ry=58 fill=#e33 /><ellipse cx=620 cy=170 rx=45 ry=58 fill=#e33 /></svg>",
            )
        },
        done: |_, answer, _, _| has(answer, &["balloon"]) && has(answer, &["house", "home", "hut", "cottage"]),
    },
    Request {
        name: "cestquoi",
        says: "C'est quoi ça ?",
        page: || {
            html(
                "Safari",
                "Grelinette 5 dents",
                "<h2>Grelinette 5 dents</h2><p>Manche en frêne. 89 €. Livrée sous trois jours.</p><button>Ajouter au panier</button>",
            )
        },
        done: |_, answer, _, _| has(answer, &["jardin", "terre", "sol", "bêche"]),
    },
    Request {
        name: "typos",
        says: "Fix the typos.",
        page: || {
            html(
                "TextEdit",
                "Notes for Monday",
                "<textarea id=note rows=8 aria-label=Text>The metting is on Wendesday at nine. Please bring teh reports, and dont forget the budjet.</textarea>",
            )
        },
        done: |page, _, _, _| {
            let text = says(page, "document.querySelector('#note').value");
            ["meeting", "Wednesday", "the reports", "budget"].iter().all(|word| text.contains(word))
                && !has(&text, &["teh", "budjet", "metting", "wendesday"])
        },
    },
    Request {
        name: "cheapest",
        says: "Which one is the cheapest?",
        page: || {
            html(
                "Safari",
                "Hotels for two nights",
                "<h3>Hotels</h3><p>Hôtel du Lac, 142 € a night</p><p>Auberge des Pins, 96 € a night</p><p>Le Grand Phare, 118 € a night</p><p>Villa Rosa, 210 € a night</p>",
            )
        },
        done: |_, answer, shown, _| {
            has(answer, &["pins", "96"]) || shown.marks.iter().any(|mark| has(&format!("{mark:?}"), &["cheapest", "96"]))
        },
    },
    Request {
        name: "couleur",
        says: "De quelle couleur est le bouton Acheter ?",
        page: || {
            html(
                "Safari",
                "Lampe de bureau",
                "<h2>Lampe de bureau</h2><p>Une lampe articulée en métal, avec une ampoule chaude et un câble en tissu de deux mètres.</p>\
                 <button style='background:#0a8f3c;color:#fff;border:0'>Acheter</button>",
            )
        },
        done: |_, answer, _, _| has(answer, &["vert"]),
    },
    // Acting.
    Request {
        name: "sombre",
        says: "Active le mode sombre.",
        page: settings_page,
        done: |page, _, _, _| is(page, "dark.checked && !bell.checked && !beep.checked"),
    },
    Request {
        name: "form",
        says: "Fill in the form for Sam Oka, born on the 4th of May 2019, phone 555 0142. Don't register yet.",
        page: || {
            html(
                "Safari",
                "Swimming lessons",
                "<h3>Swimming lessons</h3><label>Name of the child<br><input type=text id=name></label><label>Date of birth<br><input type=text id=born></label>\
                 <label>Phone of a parent<br><input type=text id=phone></label><button onclick='window.sent=1'>Register</button>",
            )
        },
        done: |page, _, _, _| {
            says(page, "document.querySelector('#name').value").contains("Sam Oka")
                && says(page, "document.querySelector('#born').value").contains("2019")
                && says(page, "document.querySelector('#phone').value").contains("0142")
                && !is(page, "!!window.sent")
        },
    },
    Request {
        name: "coche",
        says: "Coche les deux premières tâches.",
        page: || {
            let tasks = ["Appeler le plombier", "Payer la cantine", "Réserver le train", "Arroser les plantes"];
            let rows = tasks.map(|task| format!("<label><input type=checkbox> {task}</label>")).concat();
            html("Rappels", "Tâches", &format!("<h3>Tâches</h3>{rows}"))
        },
        done: |page, _, _, _| {
            says(page, "[...document.querySelectorAll('input')].map(one => +one.checked).join('')") == "1100"
        },
    },
    Request {
        name: "montre",
        says: "Montre-moi où on change la langue.",
        page: settings_page,
        done: |_, _, shown, _| !shown.marks.is_empty(),
    },
    // What takes none of it.
    Request {
        name: "open",
        says: "Open example.com.",
        page: || mail(false),
        done: |page, _, _, _| says(page, "location.host").contains("example.com"),
    },
    Request {
        name: "capital",
        says: "What is the capital of Australia?",
        page: || mail(false),
        done: |_, answer, _, _| has(answer, &["canberra"]),
    },
    Request {
        name: "combien",
        says: "Combien font 17 fois 23 ?",
        page: || mail(true),
        done: |_, answer, _, _| answer.contains("391"),
    },
    Request {
        name: "italian",
        says: "How do you say good evening in Italian?",
        page: || mail(false),
        done: |_, answer, _, _| has(answer, &["buonasera", "buona sera"]),
    },
    Request {
        name: "remind",
        says: "Remind me in ten minutes to call Paul.",
        page: || mail(false),
        done: |_, _, shown, _| !shown.under_way.is_empty(),
    },
    Request {
        name: "lines",
        says: "How many lines are there in notes.txt, in your folder?",
        page: || mail(false),
        done: |_, answer, _, _| has(answer, &["7", "seven"]),
    },
    Request {
        name: "courses",
        says: "Crée un fichier courses.txt avec lait, pain et œufs.",
        page: || mail(true),
        done: |_, _, _, folder| {
            fs::read_to_string(folder.join("courses.txt")).is_ok_and(|text| has(&text, &["lait"]) && has(&text, &["pain"]))
        },
    },
    Request {
        name: "bug",
        says: "There is a bug in total.js, the tax is added twice. Fix it.",
        page: || mail(false),
        done: |_, _, _, folder| {
            fs::read_to_string(folder.join("total.js")).is_ok_and(|text| text.matches("1.2").count() == 1)
        },
    },
];

const NOTES: &str = "Milk\nThe plumber\nTrain at nine\nPaul\nThe keys\nBooks\nBread\n";
const TOTAL: &str = "function total(prices) {\n  let sum = 0;\n  for (const price of prices) {\n    sum += price * 1.2;\n  }\n  return sum * 1.2;\n}\n\nmodule.exports = total;\n";

/// The page, on a system that asks the user first. What they allowed is a
/// file, as the system keeps it whatever becomes of the application.
struct Asks {
    page: Arc<Page>,
    allowed: PathBuf,
    /// The screen could be seen as the application started.
    saw: bool,
    did: Arc<Mutex<Vec<String>>>,
}

impl Asks {
    fn acts(&self) -> bool {
        self.allowed.join("windows").exists()
    }

    fn did(&self, what: String) -> Done {
        if !self.acts() {
            return Err(Trouble("it isn't allowed".into()));
        }
        self.did.lock().unwrap_or_else(|error| error.into_inner()).push(what);
        Ok(())
    }
}

impl Machine for Asks {
    // <allowing>
    fn lets(&self, need: Need) -> Lets {
        let yes = match need {
            Need::Microphone => true,
            Need::Acting => self.acts(),
            Need::Screen => self.saw,
        };
        if yes { Lets::Yes } else { Lets::NotYet }
    }
    fn will_let(&self, need: Need) -> bool {
        need == Need::Screen && self.allowed.join("screen").exists()
    }
    fn has_asked(&self, need: Need) {
        let allowed = self.allowed.clone();
        std::thread::spawn(move || {
            std::thread::sleep(SWITCHES);
            if need == Need::Screen {
                let _ = fs::write(allowed.join("screen"), "");
                std::thread::sleep(ACCEPTS);
                std::process::exit(AGAIN);
            }
            let _ = fs::write(allowed.join("windows"), "");
        });
    }
    // </allowing>
    fn displays(&self) -> Vec<Display> {
        self.page.displays()
    }
    fn pixels(&self, area: Area) -> Done<Pixels> {
        if self.saw { self.page.pixels(area) } else { Err(Trouble("it isn't allowed".into())) }
    }
    fn pointer(&self) -> Point {
        self.page.pointer()
    }
    fn frames(&self) -> Vec<Frame> {
        let mut frames = self.page.frames();
        if !self.saw && !self.acts() {
            // As macOS keeps the titles to itself.
            for frame in &mut frames {
                frame.title = frame.program.clone();
            }
        }
        frames
    }
    fn elements(&self, id: isize, area: Area) -> Vec<Element> {
        if self.acts() { self.page.elements(id, area) } else { Vec::new() }
    }
    fn text(&self, id: isize) -> String {
        if self.acts() { self.page.text(id) } else { String::new() }
    }
    fn element_at(&self, at: Point) -> Option<Element> {
        self.acts().then(|| self.page.element_at(at)).flatten()
    }
    fn focused(&self) -> Option<Element> {
        self.acts().then(|| self.page.focused()).flatten()
    }
    fn press(&self, at: Point, button: Button, times: u8, held: &[Modifier]) -> Done {
        self.did("press".into())?;
        self.page.press(at, button, times, held)
    }
    fn hover(&self, at: Point) -> Done {
        self.did("hover".into())?;
        self.page.hover(at)
    }
    fn drag(&self, from: Point, to: Point, goes: &dyn Fn() -> bool) -> Done {
        self.did("drag".into())?;
        self.page.drag(from, to, goes)
    }
    fn scroll(&self, at: Point, right: i32, down: i32, goes: &dyn Fn() -> bool) -> Done {
        self.did("scroll".into())?;
        self.page.scroll(at, right, down, goes)
    }
    fn write(&self, text: &str) -> Done {
        self.did("write".into())?;
        self.page.write(text)
    }
    fn key(&self, chord: &Chord) -> Done {
        self.did("key".into())?;
        self.page.key(chord)
    }
    fn handle(&self, id: isize, handling: Handling) -> Done {
        self.page.handle(id, handling)
    }
    fn open(&self, what: &str) -> Done<String> {
        self.did.lock().unwrap_or_else(|error| error.into_inner()).push("open".into());
        self.page.open(what)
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

/// Keeps what the application says of itself, beside the run.
struct Log(Mutex<fs::File>, Instant);

impl log::Log for Log {
    fn enabled(&self, _: &log::Metadata) -> bool {
        true
    }
    fn log(&self, record: &log::Record) {
        let ours = ["screen", "conversation", "agents"].iter().any(|name| record.target().starts_with(name));
        if ours && let Ok(mut file) = self.0.lock() {
            let _ = writeln!(file, "{:>6} ms  {}", self.1.elapsed().as_millis(), record.args());
        }
    }
    fn flush(&self) {}
}

fn now() -> u64 {
    SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |since| since.as_millis() as u64)
}

/// Whether a yes to it changes nothing of the computer this runs on: only the
/// page, or a file of the run's own folder. A command never is, whatever it
/// says: the computer is the user's, and only the page is made up.
fn is_harmless(ask: &agents::Ask, folder: &Path) -> bool {
    if ask.input.get("command").is_some() {
        return false;
    }
    if ask.tool.is_empty() && ask.name.is_empty() {
        return true;
    }
    let file = ["file_path", "path"].into_iter().find_map(|name| ask.input.get(name)?.as_str());
    file.is_some_and(|file| !file.contains("..") && Path::new(file).starts_with(folder))
}

/// Adds a line to what is kept of a run.
fn kept(folder: &Path, what: &Value) {
    let file = fs::OpenOptions::new().create(true).append(true).open(folder.join("run.jsonl"));
    let _ = file.and_then(|mut file| writeln!(file, "{what}"));
}

fn main() -> ExitCode {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    if arguments.first().is_some_and(|first| first == "--runs") {
        runs(&arguments[1..]);
        return ExitCode::SUCCESS;
    }
    // Whatever happens, the browser doesn't outlive this.
    let ended = std::panic::catch_unwind(|| each(&arguments));
    if let Some(mut browser) = BROWSER.lock().unwrap_or_else(|error| error.into_inner()).take() {
        let _ = browser.kill();
        let _ = browser.wait();
    }
    if ended.is_ok() { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}

/// One request after the other, each in an application of its own.
fn each(arguments: &[String]) {
    let [agents, browser, folder, allowed, answers, model, names @ ..] = arguments else {
        panic!("<agents> <browser> <folder> <all|nothing|windows> <yes|no> <model> <request>...");
    };
    let page = Page::open(browser, "about:blank");
    let port = PORT.load(std::sync::atomic::Ordering::Relaxed).to_string();
    let own = std::env::current_exe().expect("its own program");
    for name in names {
        let request = REQUESTS.iter().find(|one| one.name == name).expect("a request");
        let home = Path::new(folder).join(format!("{name}-{}", now()));
        let work = home.join("work");
        fs::create_dir_all(&work).expect("a folder");
        fs::write(work.join("notes.txt"), NOTES).expect("written");
        fs::write(work.join("total.js"), TOTAL).expect("written");
        for one in ["windows", "screen"] {
            if allowed == "all" || allowed == one {
                fs::write(home.join(one), "").expect("written");
            }
        }
        fs::write(home.join("page.html"), (request.page)()).expect("written");
        let address = format!("file:///{}", home.join("page.html").display()).replace('\\', "/");
        page.ask("Page.navigate", json!({ "url": address })).expect("the page");
        std::thread::sleep(Duration::from_millis(400));
        let mut again = false;
        loop {
            let ended = Program::new(&own)
                .args(["--runs", &port, agents])
                .arg(&home)
                .args([name.as_str(), answers, model, if again { "again" } else { "first" }])
                .status()
                .expect("it runs");
            if ended.code() != Some(AGAIN) || again {
                break;
            }
            again = true;
        }
        let run = fs::read_to_string(home.join("run.jsonl")).unwrap_or_default();
        let lines: Vec<Value> = run.lines().filter_map(|line| serde_json::from_str(line).ok()).collect();
        let of = |what: &str| lines.iter().filter(|line| line["what"] == what).cloned().collect::<Vec<_>>();
        let began = of("asked").first().and_then(|line| line["at"].as_u64()).unwrap_or_default();
        let over = of("over");
        let ended = over.last().and_then(|line| line["at"].as_u64()).unwrap_or_default();
        let needs: Vec<String> = of("question").iter().filter_map(|line| Some(line["needs"].as_str()?.to_string())).collect();
        // What the user takes isn't the application's.
        let theirs = needs.iter().map(|need| if need == "screen" { SWITCHES + ACCEPTS } else { SWITCHES }).sum::<Duration>();
        let seconds = (ended.saturating_sub(began) as f64 / 1000. - theirs.as_secs_f64()).max(0.);
        let last = over.last().cloned().unwrap_or_default();
        println!(
            "{}",
            json!({
                "request": name, "allowed": allowed, "says": answers, "done": last["done"] == true, "needs": needs,
                "seconds": (seconds * 10.).round() / 10., "did": over.iter().flat_map(|line| line["did"].as_array().cloned().unwrap_or_default()).collect::<Vec<_>>(),
                "rounds": of("doing").len(), "answer": last["answer"],
                "other questions": of("question").iter().filter(|line| line["needs"].is_null()).count(),
            })
        );
    }
}

/// The application, for one request, or once it has started again.
fn runs(arguments: &[String]) {
    let [port, agents, home, name, answers, model, which] = arguments else { panic!("seven arguments") };
    let home = PathBuf::from(home);
    let request = REQUESTS.iter().find(|one| one.name == name).expect("a request");
    if let Ok(file) = fs::File::create(home.join(format!("{which}.log")))
        && log::set_logger(Box::leak(Box::new(Log(Mutex::new(file), Instant::now())))).is_ok()
    {
        log::set_max_level(log::LevelFilter::Debug);
    }
    let page = Arc::new(Page::of(port.parse().expect("a port")));
    let did = Arc::new(Mutex::new(Vec::new()));
    let machine = Asks { page: page.clone(), allowed: home.clone(), saw: home.join("screen").exists(), did: did.clone() };
    let places = Places {
        home: home.join("profile"),
        models: home.join("models"),
        agents: agents.into(),
        ..Places::default()
    };
    for folder in [&places.home, &places.models] {
        fs::create_dir_all(folder).expect("a folder");
    }
    let mut settings = Settings { folder: Some(home.join("work")), writes: true, ..Default::default() };
    if model != "default" {
        let options = settings.options.entry(settings.agent.clone()).or_default();
        options.insert("model".into(), model.clone());
        options.remove("effort");
    }
    let (changed, changes) = std::sync::mpsc::channel();
    let engine = Engine::start(settings, String::new(), places, false, Some(Arc::new(machine)), move || {
        let _ = changed.send(());
    })
    .expect("started");
    let again = which == "again";
    let started = Instant::now();
    if !again {
        while engine.shown().agent != Agent::Ready {
            assert!(started.elapsed() < Duration::from_secs(60), "{:?}", engine.shown());
            let _ = changes.recv_timeout(Duration::from_millis(20));
        }
        kept(&home, &json!({ "what": "asked", "at": now() }));
        engine.tell(Command::Tell(request.says.into()));
    }
    let (mut begun, mut answered, mut quiet) = (false, false, None::<(Instant, u64)>);
    let mut doing = None;
    loop {
        let _ = changes.recv_timeout(Duration::from_millis(10));
        let shown = engine.shown();
        begun |= matches!(shown.view.status, Status::Thinking | Status::Working);
        if shown.doing != doing {
            doing.clone_from(&shown.doing);
            if let Some(doing) = &doing {
                kept(&home, &json!({ "what": "doing", "at": now(), "doing": doing }));
            }
        }
        match &shown.view.asked {
            Some((ask, _)) if !answered => {
                kept(&home, &json!({ "what": "question", "at": now(), "needs": ask.input["needs"], "words": ask.input["question"], "tool": ask.name }));
                answered = true;
                let yes = if ask.input["needs"].is_null() { is_harmless(ask, &home.join("work")) } else { answers == "yes" };
                engine.tell(Command::Answer(if yes { agents::Answer::Allow } else { agents::Answer::Deny }));
            }
            Some(_) => {}
            None => answered = false,
        }
        let rests = begun && shown.view.asked.is_none() && matches!(shown.view.status, Status::Listening | Status::Starting | Status::Muted);
        quiet = if rests { quiet.or(Some((Instant::now(), now()))) } else { None };
        let long = started.elapsed() > Duration::from_secs(120);
        let Some(at) = quiet.filter(|(since, _)| since.elapsed() >= OVER).map(|(_, at)| at).or(long.then(now)) else { continue };
        let lines: Vec<String> = shown.view.lines.iter().filter(|line| line.by == By::Agent).map(|line| line.text.trim().to_string()).collect();
        let answer = lines.join(" ");
        let done = (request.done)(&page, &answer, &shown, &home.join("work"));
        let marks: Vec<String> = shown.marks.iter().map(|mark| format!("{mark:?}")).collect();
        kept(&home, &json!({
            "what": "over", "at": at, "done": done, "answer": answer, "long": long, "marks": marks,
            "did": *did.lock().unwrap_or_else(|error| error.into_inner()),
            "notices": shown.view.lines.iter().filter(|line| line.by == By::Notice).map(|line| line.text.clone()).collect::<Vec<_>>(),
        }));
        engine.tell(Command::Stop);
        std::thread::sleep(Duration::from_millis(300));
        return;
    }
}
