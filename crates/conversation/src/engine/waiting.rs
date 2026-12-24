//! What the user is to be told later, for the engine: it is begun, told and
//! ended here, and taken up again when the application starts.

use super::{aside::Wake, *};
use crate::{
    under_way::{Stands, Then, What},
    waits::{self, Found, Going, Kept, Looks, MOST, Waited},
};
use jiff::{Timestamp, Zoned};
use screen::{
    machine::{Handling, Machine},
    script::{Awaited, Once},
    view::{Looker, View, Wanted},
};
use speech::Language;

/// How long the clock is trusted for: it may be set, and the computer may
/// sleep.
const CLOCK: Duration = Duration::from_secs(20);
/// How many times an agent is asked about the same one, at most.
const ASKED: usize = 12;

/// What happens to one of them, on other threads.
pub enum Happened {
    Found(Found),
    Agent(agents::Heard),
    /// What its window is like, for the agent.
    Seen(Box<Option<View>>),
}

/// All of them, the oldest first.
#[derive(Default)]
pub struct Waiting(Vec<Wait>);

struct Wait {
    id: u64,
    name: String,
    kept: Kept,
    /// It has come, and stays until the user knows.
    stands: Stands,
    going: Option<Going>,
    window: Option<isize>,
    alone: Option<Arc<dyn Machine>>,
    asks: Option<Asks>,
    /// How many times an agent was.
    asked: usize,
    /// What the user asked for when it was begun, for the agent to go on.
    request: Request,
}

/// An agent asked whether it has come.
struct Asks {
    session: Session,
    ready: bool,
    seen: Option<View>,
    said: String,
}

impl Wait {
    fn shown(&self) -> UnderWay {
        let what = match self.kept.what {
            Waited::Clock(at) => What::Reminder { at },
            _ => What::Watch,
        };
        let (name, now) = (self.name.clone(), String::new());
        UnderWay { id: self.id, what, name, now, far: None, stands: self.stands }
    }

    fn goes(&self) -> bool {
        self.stands == Stands::Goes
    }
}

impl Waiting {
    pub fn under_way(&self) -> impl Iterator<Item = UnderWay> {
        self.0.iter().map(Wait::shown)
    }

    pub fn has(&self, id: u64) -> bool {
        self.0.iter().any(|wait| wait.id == id)
    }

    /// Takes off the list those that have come and that the user `knows` of.
    pub fn seen(&mut self, knows: impl Fn(u64) -> bool) {
        self.0.retain(|wait| wait.goes() || !knows(wait.id));
    }

    /// How long until the clock is to be looked at.
    pub fn waits(&self) -> Option<Duration> {
        let now = SystemTime::now();
        let clocks = self.0.iter().filter(|wait| wait.goes()).filter_map(|wait| match wait.kept.what {
            Waited::Clock(at) => Some(at.duration_since(now).unwrap_or_default().min(CLOCK)),
            _ => None,
        });
        clocks.min()
    }
}

/// `at`, as the user reads it on a clock, with the day when it isn't today.
pub fn hour(at: SystemTime) -> String {
    let Ok(at) = Timestamp::try_from(at) else {
        return String::new();
    };
    let now = Zoned::now();
    let at = at.to_zoned(now.time_zone().clone());
    let how = if at.date() == now.date() { "%H:%M" } else { "%Y-%m-%d %H:%M" };
    at.strftime(how).to_string()
}

impl Running {
    /// Does `once` when this has come: the user is told, or the agent goes on.
    pub(super) fn tells_when(&mut self, awaited: Awaited, once: Once) -> Result<(), &'static str> {
        if matches!(awaited, Awaited::Window(..)) {
            self.may_use_windows()?;
        }
        let what: Waited = awaited.into();
        let kept = match once {
            Once::Go(say) => Kept { say, what, goes_on: true },
            Once::Say(say) if say.trim().is_empty() => Kept { say: waits::says(&what, self.words()), what, goes_on: false },
            Once::Say(say) => Kept { say, what, goes_on: false },
        };
        self.waits_for(kept, self.request.clone())
    }

    /// The same at the time that `when` tells.
    pub(super) fn reminds(&mut self, when: &str, once: Once) -> Result<(), &'static str> {
        let at = waits::time(when, &Zoned::now()).ok_or(
            "it isn't a time to come: 15:00, 20m, tomorrow 9:00, friday 9:00 or 2027-01-31 9:00",
        )?;
        let goes_on = matches!(once, Once::Go(_));
        self.waits_for(Kept { say: once.text().into(), what: Waited::Clock(at), goes_on }, self.request.clone())
    }

    fn waits_for(&mut self, kept: Kept, request: Request) -> Result<(), &'static str> {
        if self.waiting_for.0.iter().filter(|wait| wait.goes()).count() >= MOST {
            return Err("ten things are waited for already, which is the most: one has to end first");
        }
        let id = self.another();
        let (mut going, mut window, mut alone) = (None, None, None);
        if !matches!(kept.what, Waited::Clock(_)) {
            let looks = Looks::new(kept.what.clone(), self.machine.clone(), self.only.as_ref())?;
            (window, alone) = (looks.window(), looks.alone());
            let told = self.told.clone();
            let found = looks.go_on(move |found| {
                let _ = told.send(Input::Waits(id, Happened::Found(found)));
            });
            going = Some(found.map_err(|error| {
                log::warn!("waits: {error}");
                "it couldn't be begun"
            })?);
        }
        let name = waits::name(&kept, self.words());
        let stands = Stands::Goes;
        self.waiting_for.0.push(Wait { id, name, kept, stands, going, window, alone, asks: None, asked: 0, request });
        self.keeps_waits();
        Ok(())
    }

    /// Those under way are there again after a restart.
    fn keeps_waits(&self) {
        let kept: Vec<Kept> =
            self.waiting_for.0.iter().filter(|wait| wait.goes()).map(|wait| wait.kept.clone()).collect();
        if let Err(error) = waits::write(&waits::file(&self.places.agents), &kept) {
            log::warn!("waits: they aren't kept: {error}");
        }
    }

    /// Goes on with those of before the application stopped, and tells what
    /// came meanwhile.
    pub(super) fn takes_up_waits(&mut self) {
        for kept in waits::read(&waits::file(&self.places.agents)) {
            let language = self.words();
            let missed = || {
                let name = waits::name(&kept, language);
                language.pick(
                    format!("Maybe missed while I was closed: {name}"),
                    format!("Peut-être manqué pendant que j'étais fermé : {name}"),
                )
            };
            let late = match &kept.what {
                // The agent was to go on with it then, not now.
                Waited::Clock(at) if *at <= SystemTime::now() && kept.goes_on => Some(missed()),
                Waited::Clock(at) if *at <= SystemTime::now() => {
                    let (at, say) = (hour(*at), &kept.say);
                    Some(language.pick(format!("Reminder for {at}: {say}"), format!("Rappel pour {at} : {say}")))
                }
                // What they had asked for isn't known any more: the agent asks
                // them before it does what needs their yes.
                _ => match self.waits_for(kept.clone(), Request::default()) {
                    Ok(()) => None,
                    Err(why) => {
                        log::info!("waits: one of before can't be gone on with: {why}");
                        // It isn't there any more, as when it has come.
                        Some(missed())
                    }
                },
            };
            if let Some(text) = late {
                let id = self.another();
                self.tells_later(News { id, text, then: Then::Nothing });
            }
        }
        self.keeps_waits();
    }

    /// Tells what the clock says it is time for.
    pub(super) fn looks_at_the_clock(&mut self) {
        let now = SystemTime::now();
        let due = |wait: &&Wait| wait.goes() && matches!(wait.kept.what, Waited::Clock(at) if at <= now);
        let come: Vec<(u64, String)> =
            self.waiting_for.0.iter().filter(due).map(|wait| (wait.id, wait.kept.say.clone())).collect();
        for (id, say) in come {
            let text = self.words().pick(format!("Reminder: {say}"), format!("Rappel : {say}"));
            self.has_come(id, text, Then::Nothing);
        }
    }

    /// `id` is over: the user is told `text`.
    fn has_come(&mut self, id: u64, text: String, then: Then) {
        let Some(wait) = self.waiting_for.0.iter_mut().find(|wait| wait.id == id && wait.goes()) else {
            return;
        };
        if wait.kept.goes_on {
            // It is for the agent to say what came of it.
            let say = &wait.kept.say;
            let came = if text.contains(say.as_str()) { waits::says(&wait.kept.what, Language::English) } else { text };
            let wake = Wake { came, task: say.clone(), request: wait.request.clone() };
            self.waiting_for.0.retain(|wait| wait.id != id);
            self.keeps_waits();
            self.wakes_later(wake);
            return;
        }
        wait.stands = Stands::Done;
        (wait.going, wait.asks, wait.alone) = (None, None, None);
        self.keeps_waits();
        self.knows_since(format!("The user is told: \"{text}\""));
        self.tells_later(News { id, text, then });
    }

    /// Ends `id`, when it is one of these.
    pub(super) fn ends_wait(&mut self, id: u64) -> bool {
        let there = self.waiting_for.has(id);
        if there {
            self.waiting_for.0.retain(|wait| wait.id != id);
            self.keeps_waits();
        }
        there
    }

    /// Shows what `id` was about: its window, or the folder of its file.
    pub(super) fn shows_wait(&mut self, id: u64) {
        let Some(wait) = self.waiting_for.0.iter().find(|wait| wait.id == id) else {
            return;
        };
        let (window, what, machine) = (wait.window, wait.kept.what.clone(), self.machine.clone());
        let Some(machine) = machine else { return };
        // It takes a moment, and may wait for another program.
        std::thread::spawn(move || {
            let shown = match (window, &what) {
                (Some(window), _) => machine.handle(window, Handling::Front),
                (None, Waited::File(file)) => {
                    let folder = file.parent().unwrap_or(file);
                    machine.open(&folder.to_string_lossy()).map(|_| ())
                }
                _ => Ok(()),
            };
            if let Err(why) = shown {
                log::warn!("waits: it can't be shown: {why}");
            }
        });
    }

    /// Takes in what was found of `id`.
    pub(super) fn wait_happened(&mut self, id: u64, happened: Happened) {
        let language = self.words();
        let Some(wait) = self.waiting_for.0.iter_mut().find(|wait| wait.id == id && wait.goes()) else {
            return;
        };
        match happened {
            Happened::Found(Found::Come) => {
                let (say, shows) = (wait.kept.say.clone(), wait.kept.what.clone());
                let shows = match shows {
                    Waited::Program(_) | Waited::Closes { .. } | Waited::Clock(_) => Then::Nothing,
                    _ => Then::ShowMe,
                };
                self.has_come(id, say, shows);
            }
            Happened::Found(Found::Gone) => {
                let window = wait.kept.what.window().unwrap_or_default();
                let text = language.pick(
                    format!("The window \"{window}\" was closed: I can't tell when it is over any more."),
                    format!("La fenêtre « {window} » a été fermée : je ne peux plus savoir quand c'est fini."),
                );
                self.has_come(id, text, Then::Nothing);
            }
            // The agent that goes on sees for itself.
            Happened::Found(Found::Perhaps) if wait.kept.goes_on => {
                let say = wait.kept.say.clone();
                self.has_come(id, say, Then::Nothing);
            }
            Happened::Found(Found::Perhaps) => {
                if wait.asks.is_some() {
                    return;
                }
                wait.asked += 1;
                if wait.asked > ASKED {
                    let name = wait.name.clone();
                    let text = language.pick(
                        format!("I can't tell by myself: \"{name}\". Have a look."),
                        format!("Je n'arrive pas à le savoir seul : « {name} ». Jetez un œil."),
                    );
                    self.has_come(id, text, Then::ShowMe);
                } else if let Err(why) = self.asks_whether(id) {
                    log::warn!("waits: nobody can be asked: {why}");
                }
            }
            Happened::Found(Found::Nothing) => {}
            Happened::Seen(seen) => match (*seen, &mut wait.asks) {
                (Some(view), Some(asks)) => {
                    asks.seen = Some(view);
                    wait.gives();
                }
                _ => wait.asks = None,
            },
            Happened::Agent(heard) => {
                if let Some(said) = wait.agent(heard)
                    && let Some(text) = waits::answered(&said)
                {
                    self.has_come(id, text, Then::ShowMe);
                }
            }
        }
    }

    /// Asks an agent whether `id` has come, with its window as it is.
    fn asks_whether(&mut self, id: u64) -> Result<(), String> {
        let kind = self.settings.agent();
        let program = (self.finds)(kind).ok_or("its agent isn't there")?;
        let setup = Setup { bare: true, ..self.setup(waits::instructions(self.words())) };
        let sharpness = self.manners(true).sharpness;
        let Some(wait) = self.waiting_for.0.iter_mut().find(|wait| wait.id == id) else {
            return Ok(());
        };
        let alone = wait.alone.clone().ok_or("its window can't be seen")?;
        let (session, mut hearing) =
            Session::start(self.runner.as_ref(), kind, &program, &setup).map_err(|why| why.to_string())?;
        let told = self.told.clone();
        std::thread::Builder::new()
            .name("asked whether".into())
            .spawn(move || {
                let wanted = Wanted { sharpness, picture: true };
                let seen = Looker::default().look(alone.as_ref(), wanted, None).ok();
                let _ = told.send(Input::Waits(id, Happened::Seen(Box::new(seen))));
                futures::executor::block_on(async {
                    while let Some(heard) = hearing.next().await {
                        let _ = told.send(Input::Waits(id, Happened::Agent(heard)));
                    }
                });
            })
            .map_err(|error| error.to_string())?;
        wait.asks = Some(Asks { session, ready: false, seen: None, said: String::new() });
        Ok(())
    }
}

impl Wait {
    /// Gives the agent asked what it needs, once both are there.
    fn gives(&mut self) {
        let Some(asks) = &mut self.asks else { return };
        let Some(view) = asks.seen.take_if(|_| asks.ready) else { return };
        let message = Message {
            text: format!("{}\n<waits>{}</waits>", view.told(), self.kept.say),
            picture: view.picture.filter(|_| asks.session.sees()).map(|picture| picture.bytes.clone()),
            said: String::new(),
        };
        if let Err(error) = asks.session.send(message) {
            log::warn!("waits: its agent couldn't be written to: {error}");
            self.asks = None;
        }
    }

    /// Takes in what the agent asked answers: all of it, once it is whole.
    fn agent(&mut self, heard: agents::Heard) -> Option<String> {
        let asks = self.asks.as_mut()?;
        let agents::Heard::Line(line) = heard else {
            self.asks = None;
            return None;
        };
        for event in asks.session.heard(&line) {
            match event {
                Event::Ready => asks.ready = true,
                Event::Asked(question, _) => drop(asks.session.answer(&question, Answer::Deny)),
                Event::Said(Said::Text { text, .. }) => asks.said.push_str(&text),
                Event::Said(Said::Ended { failed, .. }) => {
                    let said = self.asks.take().map(|asks| asks.said);
                    return said.filter(|_| !failed);
                }
                Event::Lost => {
                    self.asks = None;
                    return None;
                }
                _ => {}
            }
        }
        self.gives();
        None
    }
}
