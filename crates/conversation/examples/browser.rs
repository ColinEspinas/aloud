//! Gives the real agent a browser of its own for a computer, that no one
//! sees, and times what it does there. The user's screen, pointer and
//! keyboard are not touched.
//!
//! `cargo run --release -p conversation --example browser -- <models> <agents> <browser> <page> <model> <effort> [yes|no] <request>...`
//!
//! A request that begins with `+3.5:` is said that many seconds after the one
//! before it, whatever goes on.

use base64::{Engine as _, prelude::BASE64_STANDARD};
use conversation::{
    Command, Engine, Settings, Status,
    engine::{Agent, Places},
    talk::By,
};
use screen::machine::{
    Area, Button, Chord, Display, Done, Element, Frame, Handling, Hands, Key, Machine, Modifier,
    Pixels, Point, Trouble,
};
use serde_json::{Value, json};
use std::{
    net::TcpStream,
    process::{Child, Stdio},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tungstenite::{Message, WebSocket, stream::MaybeTlsStream};

const WIDTH: i32 = 1280;
const HEIGHT: i32 = 800;

struct Page {
    socket: Mutex<(WebSocket<MaybeTlsStream<TcpStream>>, u64)>,
    pointer: Mutex<Point>,
}

static BROWSER: Mutex<Option<Child>> = Mutex::new(None);

/// What can be acted on in the page, as the page tells it.
const ELEMENTS: &str = r#"
(only => {
  const role = e => {
    const said = e.getAttribute('role');
    if (['button','link','checkbox','tab','option'].includes(said)) return said;
    if (said === 'menuitem') return 'menu item';
    if (e.tagName === 'A') return 'link';
    if (e.tagName === 'SELECT') return 'list box';
    if (e.tagName === 'TEXTAREA' || e.isContentEditable) return 'field';
    if (e.tagName === 'INPUT') return ['checkbox','radio'].includes(e.type) ? 'checkbox'
      : ['button','submit'].includes(e.type) ? 'button' : 'field';
    return 'button';
  };
  const known = 'a[href],button,input,select,textarea,summary,[role=button],[role=link],[role=checkbox],[role=tab],[role=option],[role=menuitem],[contenteditable=true]';
  const one = e => {
    const r = e.getBoundingClientRect();
    const name = e.getAttribute('aria-label') || (e.labels && e.labels[0] && e.labels[0].innerText)
      || e.getAttribute('placeholder') || e.innerText || e.title || '';
    const kind = role(e);
    const value = kind === 'checkbox' ? (e.checked || e.ariaChecked === 'true' ? 'checked' : 'off')
      : kind === 'field' ? (e.type === 'password' ? 'a password' : (e.value ?? e.innerText)) : '';
    return { role: kind, name: name.trim().slice(0, 200), value, x: r.x, y: r.y, w: r.width, h: r.height, on: !e.disabled };
  };
  if (only === 'focused') {
    const e = document.activeElement;
    return e && e !== document.body && e.matches(known) ? [one(e)] : [];
  }
  if (only) {
    const e = document.elementFromPoint(only[0], only[1])?.closest(known);
    return e ? [one(e)] : [];
  }
  return [...document.querySelectorAll(known)].map(one)
    .filter(e => e.w > 2 && e.h > 2 && e.y + e.h > 0 && e.y < innerHeight && e.x < innerWidth);
})"#;

impl Page {
    fn open(browser: &str, page: &str) -> Self {
        let folder = std::env::temp_dir().join(format!("aloud-browser-{}", std::process::id()));
        let child = std::process::Command::new(browser)
            .args([
                "--headless=new",
                "--remote-debugging-port=0",
                "--no-first-run",
                "--no-default-browser-check",
                "--lang=en-US",
                &format!("--window-size={WIDTH},{HEIGHT}"),
                &format!("--user-data-dir={}", folder.display()),
                page,
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("the browser started");
        *BROWSER.lock().unwrap_or_else(|error| error.into_inner()) = Some(child);
        let started = Instant::now();
        let address = loop {
            assert!(started.elapsed() < Duration::from_secs(20), "the browser answers");
            std::thread::sleep(Duration::from_millis(100));
            let port = std::fs::read_to_string(folder.join("DevToolsActivePort"))
                .ok()
                .and_then(|said| said.lines().next()?.parse::<u16>().ok());
            if let Some(address) = port.and_then(page_of) {
                break address;
            }
        };
        let (socket, _) = tungstenite::connect(address).expect("the page's socket");
        // One that never answers ends the trial instead of holding it.
        if let MaybeTlsStream::Plain(stream) = socket.get_ref() {
            let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
        }
        let page = Self {
            socket: Mutex::new((socket, 0)),
            pointer: Mutex::default(),
        };
        page.ask(
            "Emulation.setDeviceMetricsOverride",
            json!({ "width": WIDTH, "height": HEIGHT, "deviceScaleFactor": 1, "mobile": false }),
        )
        .expect("a size");
        page
    }

    fn ask(&self, method: &str, params: Value) -> Done<Value> {
        let mut socket = self.socket.lock().unwrap_or_else(|error| error.into_inner());
        socket.1 += 1;
        let id = socket.1;
        let asked = json!({ "id": id, "method": method, "params": params }).to_string();
        let lost = |error: tungstenite::Error| Trouble(error.to_string());
        socket.0.send(Message::text(asked)).map_err(lost)?;
        loop {
            let Message::Text(said) = socket.0.read().map_err(lost)? else {
                continue;
            };
            let said: Value =
                serde_json::from_str(&said).map_err(|error| Trouble(error.to_string()))?;
            if said["id"] == id {
                return match said.get("error") {
                    Some(error) => Err(Trouble(error["message"].to_string())),
                    None => Ok(said["result"].clone()),
                };
            }
        }
    }

    fn evaluate(&self, script: &str) -> Value {
        self.ask(
            "Runtime.evaluate",
            json!({ "expression": script, "returnByValue": true }),
        )
        .map(|said| said["result"]["value"].clone())
        .unwrap_or_default()
    }

    fn listed(&self, only: &str) -> Vec<Element> {
        self.evaluate(&format!("{ELEMENTS}({only})"))
            .as_array()
            .into_iter()
            .flatten()
            .map(|e| {
                let number = |name: &str| e[name].as_f64().unwrap_or_default() as i32;
                let text = |name: &str| e[name].as_str().unwrap_or_default().to_string();
                Element {
                    role: match e["role"].as_str() {
                        Some("link") => "link",
                        Some("checkbox") => "checkbox",
                        Some("tab") => "tab",
                        Some("option") => "option",
                        Some("menu item") => "menu item",
                        Some("list box") => "list box",
                        Some("field") => "field",
                        _ => "button",
                    },
                    name: text("name"),
                    value: text("value"),
                    area: Area {
                        x: number("x"),
                        y: number("y"),
                        width: number("w"),
                        height: number("h"),
                    },
                    enabled: e["on"].as_bool().unwrap_or(true),
                }
            })
            .collect()
    }

    fn mouse(&self, kind: &str, at: Point, more: Value) -> Done {
        *self.pointer.lock().unwrap_or_else(|error| error.into_inner()) = at;
        let mut params = json!({ "type": kind, "x": at.x, "y": at.y });
        if let (Some(params), Some(more)) = (params.as_object_mut(), more.as_object()) {
            params.extend(more.clone());
        }
        self.ask("Input.dispatchMouseEvent", params).map(|_| ())
    }
}

/// The address of the first page's socket.
fn page_of(port: u16) -> Option<String> {
    let said = ureq::get(&format!("http://127.0.0.1:{port}/json/list"))
        .timeout(Duration::from_secs(3))
        .call()
        .ok()?
        .into_string()
        .ok()?;
    let pages: Value = serde_json::from_str(&said).ok()?;
    pages
        .as_array()?
        .iter()
        .find(|page| {
            // Not one of the browser's own.
            page["type"] == "page"
                && !page["url"].as_str().is_some_and(|url| url.starts_with("chrome"))
        })?["webSocketDebuggerUrl"]
        .as_str()
        .map(str::to_string)
}

fn held(modifiers: &[Modifier]) -> i32 {
    modifiers
        .iter()
        .map(|modifier| match modifier {
            Modifier::Alt => 1,
            Modifier::Control => 2,
            Modifier::System => 4,
            Modifier::Shift => 8,
        })
        .sum()
}

impl Machine for Page {
    fn displays(&self) -> Vec<Display> {
        vec![Display {
            area: whole(),
            scale: 1.,
        }]
    }
    fn pixels(&self, area: Area) -> Done<Pixels> {
        let clip = json!({ "x": area.x, "y": area.y, "width": area.width, "height": area.height, "scale": 1 });
        let shot = self.ask(
            "Page.captureScreenshot",
            json!({ "format": "png", "clip": clip, "optimizeForSpeed": true }),
        )?;
        let bytes = BASE64_STANDARD
            .decode(shot["data"].as_str().unwrap_or_default())
            .map_err(|error| Trouble(error.to_string()))?;
        let mut picture = image::load_from_memory(&bytes)
            .map_err(|error| Trouble(error.to_string()))?
            .into_rgba8();
        for pixel in picture.pixels_mut() {
            pixel.0.swap(0, 2);
        }
        Ok(Pixels {
            width: picture.width(),
            height: picture.height(),
            bytes: picture.into_raw(),
        })
    }
    fn pointer(&self) -> Point {
        *self.pointer.lock().unwrap_or_else(|error| error.into_inner())
    }
    fn frames(&self) -> Vec<Frame> {
        let title = self.evaluate("document.title + '|' + location.href");
        vec![Frame {
            id: 1,
            title: title
                .as_str()
                .and_then(|title| title.split('|').next())
                .unwrap_or_default()
                .into(),
            program: "chrome".into(),
            area: whole(),
            minimised: false,
        }]
    }
    fn elements(&self, _: isize, _: Area) -> Vec<Element> {
        self.listed("null")
    }
    fn text(&self, _: isize) -> String {
        self.evaluate("document.body.innerText")
            .as_str()
            .unwrap_or_default()
            .into()
    }
    fn element_at(&self, at: Point) -> Option<Element> {
        self.listed(&format!("[{},{}]", at.x, at.y)).pop()
    }
    fn focused(&self) -> Option<Element> {
        self.listed("'focused'").pop()
    }
    fn press(&self, at: Point, button: Button, times: u8, keys: &[Modifier]) -> Done {
        let button = match button {
            Button::Left => "left",
            Button::Right => "right",
            Button::Middle => "middle",
        };
        self.mouse("mouseMoved", at, json!({}))?;
        for count in 1..=times {
            let more = json!({ "button": button, "clickCount": count, "modifiers": held(keys) });
            self.mouse("mousePressed", at, more.clone())?;
            self.mouse("mouseReleased", at, more)?;
        }
        Ok(())
    }
    fn hover(&self, at: Point) -> Done {
        self.mouse("mouseMoved", at, json!({}))
    }
    fn drag(&self, from: Point, to: Point, _: &dyn Fn() -> bool) -> Done {
        self.mouse("mousePressed", from, json!({ "button": "left", "clickCount": 1 }))?;
        self.mouse("mouseMoved", to, json!({ "button": "left" }))?;
        self.mouse("mouseReleased", to, json!({ "button": "left", "clickCount": 1 }))
    }
    fn scroll(&self, at: Point, right: i32, down: i32, _: &dyn Fn() -> bool) -> Done {
        self.mouse(
            "mouseWheel",
            at,
            json!({ "deltaX": right * 100, "deltaY": down * 100 }),
        )
    }
    fn write(&self, text: &str) -> Done {
        for (index, line) in text.split('\n').enumerate() {
            if index > 0 {
                self.key(&Chord {
                    held: Vec::new(),
                    key: Key::Enter,
                })?;
            }
            if !line.is_empty() {
                self.ask("Input.insertText", json!({ "text": line }))?;
            }
        }
        Ok(())
    }
    fn key(&self, chord: &Chord) -> Done {
        let (name, code, writes) = match chord.key {
            Key::Writes(letter) => (
                letter.to_string(),
                letter.to_ascii_uppercase() as u32,
                chord.held.is_empty().then(|| letter.to_string()),
            ),
            Key::Enter => ("Enter".into(), 13, Some("\r".into())),
            Key::Tab => ("Tab".into(), 9, None),
            Key::Escape => ("Escape".into(), 27, None),
            Key::Backspace => ("Backspace".into(), 8, None),
            Key::Delete => ("Delete".into(), 46, None),
            Key::Space => (" ".into(), 32, Some(" ".into())),
            Key::Up => ("ArrowUp".into(), 38, None),
            Key::Down => ("ArrowDown".into(), 40, None),
            Key::Left => ("ArrowLeft".into(), 37, None),
            Key::Right => ("ArrowRight".into(), 39, None),
            Key::Home => ("Home".into(), 36, None),
            Key::End => ("End".into(), 35, None),
            Key::PageUp => ("PageUp".into(), 33, None),
            Key::PageDown => ("PageDown".into(), 34, None),
            _ => return Err(Trouble("There is no such key here.".into())),
        };
        let mut down = json!({ "type": "keyDown", "key": name, "windowsVirtualKeyCode": code, "modifiers": held(&chord.held) });
        if let Some(writes) = writes {
            down["text"] = json!(writes);
        }
        if chord.held == [Modifier::Control] && chord.key == Key::Writes('a') {
            down["commands"] = json!(["selectAll"]);
        }
        self.ask("Input.dispatchKeyEvent", down)?;
        self.ask(
            "Input.dispatchKeyEvent",
            json!({ "type": "keyUp", "key": name, "windowsVirtualKeyCode": code }),
        )
        .map(|_| ())
    }
    fn handle(&self, _: isize, _: Handling) -> Done {
        Ok(())
    }
    fn open(&self, what: &str) -> Done<String> {
        if !what.starts_with("http") {
            return Err(Trouble(format!("there is no application called {what} here")));
        }
        self.ask("Page.navigate", json!({ "url": what }))?;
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

fn whole() -> Area {
    Area {
        x: 0,
        y: 0,
        width: WIDTH,
        height: HEIGHT,
    }
}

/// Says what the agent does, and when.
struct Log(Instant);

impl log::Log for Log {
    fn enabled(&self, _: &log::Metadata) -> bool {
        true
    }
    fn log(&self, record: &log::Record) {
        let ours = ["screen", "conversation", "agents"]
            .iter()
            .any(|name| record.target().starts_with(name));
        if ours {
            println!("    {:>6} ms  {}", self.0.elapsed().as_millis(), record.args());
        }
    }
    fn flush(&self) {}
}

fn main() {
    // Whatever happens, the browser doesn't outlive this.
    let asked = std::env::args().skip(1);
    let ended = std::panic::catch_unwind(|| tried(asked));
    if let Some(mut browser) = BROWSER
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .take()
    {
        let _ = browser.kill();
        let _ = browser.wait();
    }
    std::process::exit(i32::from(ended.is_err()));
}

fn tried(arguments: std::iter::Skip<std::env::Args>) {
    let mut arguments = arguments.peekable();
    let mut next = || arguments.next().expect("an argument");
    let places = Places {
        home: std::env::temp_dir().join("aloud-example"),
        models: next().into(),
        agents: next().into(),
        resumes: std::env::var("RESUMES").ok(),
    };
    let page = Arc::new(Page::open(&next(), &next()));
    let mut settings = Settings {
        folder: Some(std::env::temp_dir()),
        writes: true,
        ..Default::default()
    };
    let options = settings.options.entry(settings.agent.clone()).or_default();
    options.insert("model".into(), next());
    options.insert("effort".into(), next());
    let yes = arguments
        .next_if(|said| said == "yes" || said == "no")
        .is_none_or(|said| said == "yes");
    let (changed, changes) = std::sync::mpsc::channel();
    let engine = Engine::start(
        settings,
        String::new(),
        places,
        false,
        Some(page.clone()),
        move || {
            let _ = changed.send(());
        },
    )
    .expect("started");
    let started = Instant::now();
    while engine.shown().agent != Agent::Ready {
        assert!(started.elapsed() < Duration::from_secs(60), "{:?}", engine.shown());
        let _ = changes.recv_timeout(Duration::from_millis(20));
    }
    if log::set_logger(Box::leak(Box::new(Log(Instant::now())))).is_ok() {
        log::set_max_level(log::LevelFilter::Debug);
    }
    let later = |arguments: &mut std::iter::Peekable<_>| {
        let said: String = arguments.next_if(|said: &String| said.starts_with('+'))?;
        let (seconds, said) = said[1..].split_once(':').expect("seconds, then what is said");
        let seconds = seconds.parse().expect("how many seconds");
        Some((Duration::from_secs_f32(seconds), said.to_string()))
    };
    while let Some(request) = arguments.next() {
        let mut next = later(&mut arguments);
        println!("\n> {request}");
        let before = engine.shown().view.lines.len();
        let asked = Instant::now();
        engine.tell(Command::Tell(request));
        let (mut begun, mut first, mut acted) = (false, None, None);
        let mut answered = false;
        loop {
            let _ = changes.recv_timeout(Duration::from_millis(5));
            if let Some((_, said)) = next.take_if(|(at, _)| asked.elapsed() >= *at) {
                println!("\n> after {:.1?}: {said}", asked.elapsed());
                engine.tell(Command::Tell(said));
                next = later(&mut arguments);
            }
            let shown = engine.shown();
            begun |= shown.view.status == Status::Thinking;
            if first.is_none() && shown.view.timing.first_word.is_some() {
                first = shown.view.timing.first_word;
            }
            if acted.is_none() && (shown.pointer.is_some() || shown.doing.is_some()) {
                acted = Some(asked.elapsed());
            }
            match &shown.view.asked {
                Some((ask, _)) if !answered => {
                    println!("    asked {}: {}", ask.input, if yes { "yes" } else { "no" });
                    answered = true;
                    engine.tell(Command::Answer(if yes {
                        agents::Answer::Allow
                    } else {
                        agents::Answer::Deny
                    }));
                }
                Some(_) => {}
                None => answered = false,
            }
            if begun && next.is_none() && matches!(shown.view.status, Status::Listening | Status::Starting | Status::Muted) {
                break;
            }
            if asked.elapsed() > Duration::from_secs(90) {
                println!("    not over: {:?}", shown.view.status);
                engine.tell(Command::Stop);
                std::thread::sleep(Duration::from_secs(1));
                break;
            }
        }
        let shown = engine.shown();
        for line in &shown.view.lines[before..] {
            if line.by != By::User {
                println!("  {:?}: {}", line.by, line.text.trim());
            }
        }
        println!("  room: {:?}", shown.room);
        if let Some(written) = &shown.view.written {
            println!("  written: {:?}", written.text);
        }
        for mark in &shown.marks {
            println!("  drawn: {mark:?}");
        }
        let after = |time: Option<Duration>| time.map_or(0, |time| time.as_millis());
        println!(
            "  first word {} ms, first act {} ms, over {} ms; the page: {}",
            after(first),
            after(acted),
            asked.elapsed().as_millis(),
            page.evaluate("JSON.stringify(window.happened || location.href)")
        );
    }
    let _ = page.ask("Browser.close", json!({}));
}
