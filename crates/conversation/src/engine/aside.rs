//! What goes on beside the conversation, for the engine: it is begun and ended
//! here, asks and tells between two sentences, and is all in one list.

use super::{own::Back, *};
use crate::{
    beside::{Begins, Happened, MOST},
    itself::Asked,
    under_way::{Then, What},
};
use screen::{
    doer::{Replaced, Wrote},
    machine,
    machine::Handling,
    private,
    script::{Own, Step},
};
use serde_json::{Map, Value};
use std::fmt::Write as _;

/// How often it is looked at, while something acts beside the conversation.
const LOOKED_AT: Duration = Duration::from_millis(250);
/// How long nobody speaks for before something is told by itself.
const BETWEEN: Duration = Duration::from_millis(900);
/// How long the agent's own question is let wait for its answer, before
/// another is asked.
const ANSWERED: Duration = Duration::from_secs(30);
/// How long what was told stays, with its button, and how long it has before
/// something else takes its place.
const STAYS: Duration = Duration::from_secs(12);
const APART: Duration = Duration::from_secs(4);
/// The most characters of what came of one that the agent is told.
const TOLD: usize = 300;
/// What it is told while they are in a call.
const IN_A_CALL: &str = "The user is in a call: most of what they say is for the others there.\n";

/// What waits to be told, and what was.
#[derive(Default)]
pub struct Aside {
    /// What is to be told.
    news: VecDeque<News>,
    /// Since when nobody speaks.
    quiet: Option<Instant>,
    /// When something was last told.
    told: Option<Instant>,
    /// What the agent of the conversation is told with the next message.
    since: Vec<String>,
    /// The hands of the user are watched for Escape alone.
    watches: bool,
    /// The one whose window they look at.
    peeks: Option<u64>,
    /// What the agent waited for has come: it is to go on with it.
    wakes: VecDeque<Wake>,
}

/// What an agent goes on with once it has come.
pub(super) struct Wake {
    /// What has, in words.
    pub came: String,
    /// What it then does, as it wrote it.
    pub task: String,
    /// What the user had asked for: that alone allows something.
    pub request: Request,
}

impl Running {
    /// Does `step`, about what goes on beside the conversation. The agent is
    /// told why when it isn't done.
    pub(super) fn does_aside(&mut self, step: Own) {
        let told = Step::Own(step.clone()).told();
        let done = match step {
            Own::Behind { window, name, task } => self.begins_behind(&window, name, task),
            Own::End(name) => self.ends_named(&name),
            Own::When(awaited, say) => self.tells_when(awaited, say),
            Own::Remind(when, say) => self.reminds(&when, say),
            Own::Aside | Own::Remember(_) | Own::Forget(_) | Own::Setting(..) | Own::Resume(_) => Ok(()),
        };
        if let Err(why) = done {
            self.own.told.push(format!("{told} wasn't done: {why}."));
        }
    }

    /// Has `task` done in the window called `window`, by an agent of its own.
    fn begins_behind(&mut self, window: &str, name: String, task: String) -> Result<(), &'static str> {
        self.may_use_windows()?;
        let frames = self.machine.as_ref().map(|machine| machine.frames()).unwrap_or_default();
        let window = machine::named(&frames, window)
            .ok_or("there is no such window: go by the titles given with the screen")?
            .clone();
        if self.beside.adds(window.id, &task) {
            return Ok(());
        }
        if self.beside.going() >= MOST {
            return Err("three are under way, which is the most: one has to end first");
        }
        let machine = (self.only)(window.id).ok_or("nothing can be done behind on this computer: do it in front")?;
        let kind = self.settings.agent();
        let program = (self.finds)(kind).ok_or("its agent isn't on this computer")?;
        let setup = Setup { bare: true, ..self.setup(beside::instructions(&self.settings)) };
        let (session, hearing) =
            Session::start(self.runner.as_ref(), kind, &program, &setup).map_err(|why| {
                log::warn!("behind: {why}");
                "its agent couldn't be started"
            })?;
        let id = self.another();
        let begins = Begins {
            id,
            window,
            machine,
            session,
            hearing,
            name,
            task,
            request: self.request.clone(),
            // Nobody watches it go from one thing to the next.
            manners: doer::Manners { pace: doer::Pace::Fast, ..self.manners(true) },
            language: self.words(),
        };
        self.beside.begin(begins).map_err(|error| {
            log::warn!("behind: {error}");
            "it couldn't be begun"
        })
    }

    /// Does what the user asked of the application itself.
    pub(super) fn does_itself(&mut self, asked: Asked) {
        let done = match asked {
            Asked::Private => self.keeps_private(),
            Asked::Voice(said) => {
                self.says_of_voice(said, Instant::now());
                Ok(())
            }
            Asked::Others(said) => {
                self.says_of_others(said, Instant::now());
                Ok(())
            }
            Asked::Writes(text) => {
                match &self.doer {
                    Some(doer) if self.acting() => doer.writes(text),
                    _ => self.answers_with(
                        "I'm not allowed to write on your screen: it is in the settings.",
                        "Je n'ai pas le droit d'écrire sur votre écran : c'est dans les réglages.",
                    ),
                }
                Ok(())
            }
        };
        if let Err(why) = done {
            log::info!("it can't be done: {why}");
        }
    }

    /// Their own words are where their cursor is, or aren't.
    pub(super) fn their_words(&mut self, wrote: Wrote) {
        if self.steps == 0 && !self.finishing {
            self.next.doing = None;
            self.talk.acts(false);
        }
        match wrote {
            // They see them, or were told why not.
            Wrote::Whole | Wrote::Refused => {}
            Wrote::Nowhere => self.answers_with(
                "Put your cursor where it goes, and say it again.",
                "Mettez votre curseur au bon endroit, et redites-le.",
            ),
            Wrote::Not => self.answers_with("It isn't all written.", "Tout n'est pas écrit."),
        }
    }

    /// What they had selected is something else now, and may be put back.
    pub(super) fn replaced(&mut self, replaced: Replaced) {
        let text = self.words().pick("Replaced", "Remplacé");
        self.tells(text.into(), Some(Back::Replaced(replaced)));
    }

    pub(super) fn put_back(&mut self, back: bool) {
        if !back {
            let keys = if cfg!(target_os = "macos") { "Cmd+Z" } else { "Ctrl+Z" };
            let (english, french) = (
                format!("The text has changed since. {keys} may put it back."),
                format!("Le texte a changé depuis. {keys} peut le remettre."),
            );
            self.answers_with(&english, &french);
        }
    }

    pub(super) fn answers_with(&mut self, english: &str, french: &str) {
        let text = self.words().pick(english, french);
        self.says_itself(text);
        self.tells(text.into(), None);
    }

    /// The window in front isn't looked at any more. It is known by its site,
    /// or by its application.
    fn keeps_private(&mut self) -> Result<(), &'static str> {
        let machine = self.machine.clone().ok_or("nothing is looked at")?;
        let frames = machine.frames();
        let frame = frames.iter().find(|frame| !frame.minimised).ok_or("there is no window")?;
        let Some(rule) = private::rule(machine.as_ref(), frame) else {
            self.answers_with("I don't look at this window.", "Je ne regarde pas cette fenêtre.");
            return Ok(());
        };
        let text = self.words().pick(
            format!("I don't look at {rule} any more."),
            format!("Je ne regarde plus {rule}."),
        );
        self.says_itself(&text);
        let mut private = self.settings.private.clone();
        private.retain(|kept| *kept != rule);
        private.push(rule);
        self.sets(Map::from_iter([("private".to_string(), Value::from(private))]), text);
        Ok(())
    }

    /// Ends the one the agent calls `name`.
    fn ends_named(&mut self, name: &str) -> Result<(), &'static str> {
        self.gathers();
        let wanted = approval::plain(name);
        let all = &self.next.under_way;
        let called = |is: &dyn Fn(&str) -> bool| all.iter().find(|one| is(&approval::plain(&one.name)));
        let found = called(&|name| name == wanted)
            .or_else(|| called(&|name| name.contains(&wanted) || wanted.contains(name)));
        let id = found.ok_or("nothing under way has that name")?.id;
        self.ends(id);
        Ok(())
    }

    /// Ends `id`, whatever it is.
    pub(super) fn ends(&mut self, id: u64) {
        if self.beside.end(id).is_some() || self.ends_wait(id) || self.ends_lesson(id) {
            self.puts_away(id);
        }
        self.ends_notes(id);
    }

    /// The user said to stop what is done behind their window: `id`, or the
    /// only one.
    pub(super) fn ends_behind(&mut self, id: Option<u64>) {
        let id = id.or_else(|| {
            let mut going = self.beside.under_way().into_iter().filter(|one| one.goes());
            going.next().map(|one| one.id)
        });
        if let Some(id) = id
            && let Some(name) = self.beside.end(id)
        {
            self.puts_away(id);
            self.stopped(&[name]);
        }
    }

    /// Escape was pressed twice: nothing acts any more, wherever it is.
    pub(super) fn stops_all(&mut self) {
        let names = self.beside.end_all();
        self.peeks(None);
        if !names.is_empty() {
            self.stopped(&names);
        }
    }

    /// Says that these were stopped, once: the user may want them again.
    fn stopped(&mut self, names: &[String]) {
        let names = names.join(", ");
        self.aside.since.push(format!("The user stopped \"{names}\"."));
        let text = self.words().pick(format!("Stopped: {names}"), format!("Arrêté : {names}"));
        self.tells(text, None);
    }

    /// Nothing of `id` waits to be told, or is looked at.
    fn puts_away(&mut self, id: u64) {
        self.aside.news.retain(|news| news.id != id);
        self.next.news.take_if(|news| news.id == id);
        if self.aside.peeks == Some(id) {
            self.peeks(None);
        }
    }

    /// Brings the window of `id` to the front.
    pub(super) fn shows(&mut self, id: u64) {
        let window = self.beside.window(id);
        if let (Some(window), Some(machine)) = (window, self.machine.clone()) {
            // It takes a moment, and may wait for another program.
            std::thread::spawn(move || {
                if let Err(why) = machine.handle(window, Handling::Front) {
                    log::warn!("behind: its window can't be shown: {why}");
                }
            });
        }
        self.shows_wait(id);
        self.beside.seen(|over| over == id);
        self.waiting_for.seen(|over| over == id);
        self.next.news.take_if(|news| news.id == id);
    }

    /// Shows what is done in the window of `id`, or no longer.
    pub(super) fn peeks(&mut self, id: Option<u64>) {
        self.aside.peeks = id;
        self.next.peek = None;
        self.beside.look(id);
    }

    /// Takes in what happened to what is done behind.
    pub(super) fn beside_happened(&mut self, id: u64, happened: Happened) {
        if let Happened::Sees(peek) = happened {
            if self.beside.is_looked_at(id) {
                self.next.peek = Some(peek);
            }
            return;
        }
        let Some(over) = self.beside.take(id, happened) else {
            return;
        };
        if self.aside.peeks == Some(id) {
            self.peeks(None);
        }
        let said: String = over.said.chars().take(TOLD).collect();
        self.knows_since(format!("\"{}\" is over: {said}", over.name));
        let then = if over.failed { Then::Nothing } else { Then::ShowMe };
        self.tells_later(News { id, text: over.said, then });
    }

    /// The agent of the conversation is told this with the next message.
    pub(super) fn knows_since(&mut self, what: String) {
        self.aside.since.push(what);
    }

    /// Has the user told something by itself, once nobody speaks.
    pub(super) fn tells_later(&mut self, news: News) {
        self.aside.news.push_back(news);
    }

    /// Has the agent go on with `wake`, once nobody speaks.
    pub(super) fn wakes_later(&mut self, wake: Wake) {
        self.aside.wakes.push_back(wake);
    }

    /// The agent goes on with what it waited for.
    fn wakes(&mut self, wake: Wake, now: Instant) {
        if self.next.agent != Agent::Ready {
            let text = self.words().pick(
                format!("This has come, and I couldn't go on with it: {}", wake.task),
                format!("C'est arrivé, et je n'ai pas pu continuer : {}", wake.task),
            );
            let id = self.another();
            self.tells_later(News { id, text, then: Then::Nothing });
            return;
        }
        self.consent.begins(&wake.request.said, false);
        self.request = wake.request;
        let acts = self.talk.wakes(acting::woken(&wake.came, &wake.task), self.may_say(), now);
        self.act(acts);
    }

    /// Whether nobody has said anything for a moment, and nothing is waited for
    /// from them.
    pub(super) fn is_calm(&self, now: Instant) -> bool {
        let quiet = self.aside.quiet.map(|since| now.saturating_duration_since(since));
        self.talk.is_quiet()
            && quiet.is_some_and(|quiet| quiet >= BETWEEN && (quiet >= ANSWERED || !self.talk.asked_last()))
    }

    /// Says what the application itself answers to what they just asked.
    fn says_itself(&mut self, text: &str) {
        let acts = self.talk.tells(text, self.may_say());
        self.act(acts);
    }

    /// How long until something is to be looked at here.
    pub(super) fn aside_waits(&self) -> Option<Duration> {
        let waits = self.beside.going() > 0
            || !self.aside.news.is_empty()
            || !self.aside.wakes.is_empty()
            || self.is_holding();
        waits.then_some(LOOKED_AT).into_iter().chain(self.waiting_for.waits()).min()
    }

    /// Whether something may be said that they don't wait for. In a call,
    /// while notes are taken and while it is to be quiet, it is only written.
    pub(super) fn may_say(&self) -> bool {
        !self.next.in_call && !self.next.muted && !self.noting.takes()
    }

    /// Asks and tells what there is to, between two sentences.
    pub(super) fn goes_on_aside(&mut self, now: Instant) {
        self.watches_for_escape();
        self.looks_at_the_clock();
        self.talk.behind = self.beside.going();
        self.ends_left(now);
        if !self.talk.is_quiet() {
            self.aside.quiet = None;
            return;
        }
        self.aside.quiet.get_or_insert(now);
        if !self.is_calm(now) || self.lets_go_on(now) {
            return;
        }
        if !self.talk.works()
            && !self.is_left()
            && let Some(wake) = self.aside.wakes.pop_front()
        {
            self.wakes(wake, now);
            return;
        }
        let aloud = self.may_say();
        if let Some((question, ask, first)) = self.beside.asks().or_else(|| self.asked_by_sent()) {
            let acts = self.talk.asks_beside(question, ask, aloud && first, now);
            self.act(acts);
        } else if self.aside.told.is_none_or(|told| now.saturating_duration_since(told) > APART)
            && let Some(News { id, text, then }) = self.aside.news.pop_front()
        {
            let acts = self.talk.tells(&text, aloud);
            self.aside.told = Some(now);
            self.has_news_of(id, text, then, None, STAYS);
            self.act(acts);
        }
    }

    /// Escape pressed twice stops what is done behind as well. The one that
    /// does the steps in front looks for it only while it works.
    fn watches_for_escape(&mut self) {
        let Some(machine) = self.machine.clone() else { return };
        let watches = self.beside.going() > 0;
        if watches {
            machine.watch(true);
            if machine.stopped() {
                self.stops_all();
                let acts = self.talk.stops_all();
                self.act(acts);
            }
        } else if self.aside.watches && !self.watching {
            machine.watch(false);
        }
        self.aside.watches = watches;
    }

    /// All that goes on beside the conversation is in one list, with what is
    /// asked for one of them.
    pub(super) fn gathers(&mut self) {
        let mine = |one: &UnderWay| !matches!(one.what, What::Notes { .. });
        self.next.under_way.retain(|one| !mine(one));
        self.next.under_way.extend(self.beside.under_way());
        self.next.under_way.extend(self.waiting_for.under_way());
        self.next.under_way.extend(self.lesson_under_way());
        self.next.under_way.sort_by_key(|one| one.id);
        let asks = self.talk.question().and_then(acting::is_beside);
        if asks != self.next.asks_for {
            self.next.asks_for = asks;
            // The part of the window it is about goes with the question.
            self.next.peek = None;
            self.beside.look(asks.or(self.aside.peeks));
        }
    }

    /// The user goes on to something else: what was told is known.
    pub(super) fn knows_aside(&mut self) {
        let waits = &self.aside.news;
        let knows = |id| !waits.iter().any(|news| news.id == id);
        self.beside.seen(knows);
        self.waiting_for.seen(knows);
    }

    /// What the agent is told of all this, before what the user said.
    pub(super) fn told_aside(&mut self) -> String {
        self.gathers();
        let mut told = String::new();
        for one in self.next.under_way.iter().filter(|one| one.goes()) {
            let _ = write!(told, "{}\"{}\"", if told.is_empty() { "Under way beside this: " } else { "; " }, one.name);
            match &one.what {
                What::Behind { window } => {
                    let _ = write!(told, " in \"{}\"", screen::view::harmless(window, 60));
                }
                What::Reminder { at } => {
                    let _ = write!(told, " at {}", waiting::hour(*at));
                }
                What::Watch | What::Notes { .. } | What::Lesson => {}
            }
        }
        if !told.is_empty() {
            told.push_str(".\n");
        }
        if self.next.in_call {
            told.push_str(IN_A_CALL);
        }
        for since in self.aside.since.drain(..) {
            told.push_str(&since);
            told.push('\n');
        }
        told
    }
}
