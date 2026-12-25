//! Keeps the agent there for the user, for the engine. One that gives no sign
//! is started again and asked again, and so is one that the computer slept
//! over: its connection died, and it says nothing of it. And what an agent
//! goes on with by itself waits for a silence.

use super::*;
use crate::under_way::Then;

/// How long an agent that owes a sign is waited for, and then each time it was
/// started again without one. After the last, it is left to say what is wrong
/// itself. A sign takes a second or two, and longer when what is said has to
/// go over a slow connection.
const PATIENCE: [Duration; 5] = {
    let (first, then) = if cfg!(test) { (300, 600) } else { (10_000, 30_000) };
    [
        Duration::from_millis(first),
        Duration::from_millis(then),
        Duration::from_millis(2 * then),
        Duration::from_millis(4 * then),
        Duration::from_millis(8 * then),
    ]
};
/// How far the clock goes ahead of what was waited for when the computer
/// slept meanwhile.
const SLEPT: Duration = Duration::from_secs(30);
/// How often it is seen whether the user is back.
const LOOKED_FOR: Duration = Duration::from_secs(2);

#[derive(Default)]
pub struct Alive {
    /// How many times it was started again, with no sign of it since.
    pub(super) tries: usize,
    /// The computer slept, and the user isn't known to be back.
    left: Option<Left>,
    /// What the agent says and does by itself, until nobody speaks.
    held: Option<Vec<Event>>,
    /// What those that the agent sent ask, and whether the user was asked.
    sent: Vec<(Question, Ask, bool)>,
    /// The agent is to end what it left to go on, as soon as it can be told.
    pub(super) ends: bool,
}

impl Alive {
    /// Its program ends, and what it left with it.
    pub(super) fn forgets_left(&mut self) {
        self.sent.clear();
        self.ends = false;
    }
}

struct Left {
    pointer: Option<Point>,
    /// The agent was in the middle of something.
    worked: bool,
}

impl Running {
    /// How long until something is to be looked at here.
    pub(super) fn alive_waits(&self) -> Option<Duration> {
        if self.alive.left.is_some() {
            return Some(LOOKED_FOR);
        }
        let quiet = self.session.as_ref().and_then(Session::quiet)?;
        let patience = PATIENCE.get(self.alive.tries)?;
        // While they speak, it is once they are done.
        Some(patience.saturating_sub(quiet).max(Duration::from_millis(200)))
    }

    pub(super) fn goes_on_alive(&mut self, now: Instant) {
        self.notices_return(now);
        self.notices_silence(now);
    }

    /// Has an agent that gives no sign started again, and asked again. The user
    /// is told, the first two times.
    fn notices_silence(&mut self, now: Instant) {
        if self.alive.left.is_some() || self.talk.hears() || self.talk.asks() {
            return;
        }
        let quiet = self.session.as_ref().and_then(Session::quiet);
        let (Some(quiet), Some(patience)) = (quiet, PATIENCE.get(self.alive.tries)) else {
            return;
        };
        if quiet < *patience {
            return;
        }
        let name = self.settings.agent().name();
        self.alive.tries += 1;
        log::warn!("agent: no sign of {name} for {quiet:.1?}: started again, time {}", self.alive.tries);
        let words = self.words();
        let why = match self.alive.tries {
            1 => Some(words.pick(
                format!("{name} isn't answering. I'm asking it again."),
                format!("{name} ne répond pas. Je lui redemande."),
            )),
            2 => Some(words.pick(
                format!("{name} still isn't answering. Your internet connection may be down: I'll keep trying."),
                format!("{name} ne répond toujours pas. Votre connexion internet est peut-être coupée : je continue d'essayer."),
            )),
            _ => None,
        };
        if let Some(why) = why.filter(|_| self.talk.listens()) {
            let acts = self.talk.explains(&why);
            self.act(acts);
        }
        let acts = self.takes_over(now);
        self.act(acts);
    }

    /// Another program of the agent's takes the conversation up, and is asked
    /// what the one before didn't answer.
    fn takes_over(&mut self, now: Instant) -> Vec<Act> {
        self.keeps_past();
        self.stop_acting();
        self.launch_agent();
        self.talk.asks_again(now)
    }

    /// Takes in that `gone` went by, while `waited` was to.
    pub(super) fn notices_sleep(&mut self, gone: Duration, waited: Duration) {
        if gone < waited + SLEPT {
            return;
        }
        log::info!("the computer slept: {gone:.0?} went by");
        let left = Left { pointer: self.pointer_now(), worked: self.talk.works() };
        self.alive.left.get_or_insert(left);
    }

    fn pointer_now(&self) -> Option<Point> {
        self.machine.as_ref().map(|machine| machine.pointer())
    }

    /// Whether nobody is there: the computer slept, and may do so again in a
    /// moment.
    pub(super) fn is_left(&self) -> bool {
        self.alive.left.is_some()
    }

    /// Has the agent started again once the user is back, before they ask it
    /// anything. Its connection is dead most often, and it would wait for
    /// minutes to say so.
    fn notices_return(&mut self, now: Instant) {
        let Some(left) = &self.alive.left else { return };
        let asked = self.talk.works() && !left.worked;
        if !asked && !self.talk.hears() && self.pointer_now() == left.pointer {
            return;
        }
        self.alive.left = None;
        // What it does goes on, a sleep or not, and would be lost.
        let busy = self.talk.is_at_work() || self.session.as_ref().is_some_and(Session::is_busy_behind);
        if busy || self.next.agent != Agent::Ready {
            return;
        }
        log::info!("agent: started again, now that the user is back");
        if self.talk.works() {
            let acts = self.takes_over(now);
            self.act(acts);
        } else {
            self.start_agent();
        }
    }

    /// Whether the agent may say something by itself now.
    fn may_begin(&self, now: Instant) -> bool {
        !self.talk.works() && !self.is_left() && self.is_calm(now)
    }

    /// Keeps `event` when it is of what the agent goes on with by itself, and
    /// that isn't for now. It is given back otherwise.
    pub(super) fn keeps_for_later(&mut self, event: Event, now: Instant) -> Option<Event> {
        if event == Event::ByItself {
            if self.may_begin(now) {
                self.goes_itself(now);
            } else {
                // What was held before is still to be told.
                self.alive.held.get_or_insert_default();
            }
            return None;
        }
        match &mut self.alive.held {
            Some(held) if matches!(event, Event::Said(_) | Event::Asked(..) | Event::Compacting(_)) => {
                held.push(event);
                None
            }
            _ => Some(event),
        }
    }

    /// The agent goes on with what it had begun for the user: what they allowed
    /// then still is.
    fn goes_itself(&mut self, now: Instant) {
        self.own.drops();
        self.next.doing = None;
        self.question = None;
        self.waiting.clear();
        self.splitter = Splitter::of(self.acting());
        self.steps = 0;
        if let Some(doer) = &self.doer
            && self.acting()
        {
            doer.takes_up();
            doer.join(Request { goes_on: true, ..Request::default() });
            self.watching = true;
        }
        let acts = self.talk.begins_itself(self.may_say(), now);
        self.act(acts);
    }

    /// Whether something is held.
    pub(super) fn is_holding(&self) -> bool {
        self.alive.held.is_some()
    }

    /// Goes on with what was held, now that nobody speaks. Whether there was
    /// something.
    pub(super) fn lets_go_on(&mut self, now: Instant) -> bool {
        if self.alive.held.is_none() || !self.may_begin(now) {
            return false;
        }
        let held = self.alive.held.take().unwrap_or_default();
        self.goes_itself(now);
        for event in held {
            // Two that ended one after the other are one to the user.
            if matches!(event, Event::Said(_)) && !self.talk.works() {
                self.goes_itself(now);
            }
            let acts = self.agent_does(event, now);
            self.act(acts);
        }
        true
    }

    /// The user asks for something else first: what the agent said by itself is
    /// told after, and what it asked is asked now.
    pub(super) fn puts_off_held(&mut self, now: Instant) {
        let Some(held) = self.alive.held.take() else { return };
        let mut splitter = Splitter::of(self.acting());
        let (mut words, mut steps, mut asked) = (String::new(), false, Vec::new());
        let mut takes = |parts: Vec<Part>| {
            for part in parts {
                match part {
                    Part::Words(text) => words.push_str(&text),
                    Part::Do(_) => steps = true,
                }
            }
        };
        for event in held {
            match event {
                Event::Said(Said::Text { text, .. }) => takes(splitter.push(&text)),
                Event::Said(_) => takes(splitter.finish()),
                Event::Asked(question, ask) => asked.push((question, ask)),
                _ => {}
            }
        }
        takes(splitter.finish());
        if !words.trim().is_empty() {
            let id = self.another();
            self.tells_later(News { id, text: words.trim().into(), then: Then::Nothing });
        }
        if steps {
            self.knows_since("The steps you wrote by yourself weren't done: the user was speaking. Write them again if they still matter.".into());
        }
        for (question, ask) in asked {
            let acts = self.asks(question, ask, now);
            self.act(acts);
        }
    }

    /// The program that said what is held is gone: that is all there will be.
    pub(super) fn ends_held(&mut self) {
        if let Some(held) = &mut self.alive.held {
            held.retain(|event| !matches!(event, Event::Asked(..)));
            held.push(Event::Said(Said::Ended { failed: false, text: String::new(), cost_usd: None }));
        }
    }

    /// One that the agent sent asks: between two sentences, unless they said yes
    /// to that already.
    pub(super) fn sent_asks(&mut self, question: Question, mut ask: Ask) -> Vec<Act> {
        if let Some(answer) = self.settles_behind(&ask) {
            return vec![Act::Answer(acting::of_sent(question), answer)];
        }
        self.names_guest(&mut ask, true);
        self.alive.sent.push((acting::of_sent(question), ask, false));
        Vec::new()
    }

    /// The first that is still to be answered, and whether it wasn't asked yet.
    pub(super) fn asked_by_sent(&mut self) -> Option<(Question, Ask, bool)> {
        let session = self.session.as_ref()?;
        self.alive.sent.retain(|(question, ..)| {
            acting::is_of_sent(question).is_some_and(|own| session.waits_for(&own))
        });
        let (question, ask, asked) = self.alive.sent.first_mut()?;
        let first = !std::mem::replace(asked, true);
        Some((question.clone(), ask.clone(), first))
    }

    /// The user answered `question`, which is `own` to the agent.
    pub(super) fn answers_sent(&mut self, question: &Question, own: &Question, answer: Answer) -> std::io::Result<()> {
        if let Some(at) = self.alive.sent.iter().position(|(asked, ..)| asked == question) {
            let (_, ask, _) = self.alive.sent.remove(at);
            if answer != Answer::Deny {
                self.consent.agrees(&ask);
            }
        }
        self.session.as_mut().map_or(Ok(()), |session| session.answer(own, answer))
    }

    /// Has the agent end what it left, once what they stopped is over. What they
    /// say first is for it to go by.
    pub(super) fn ends_left(&mut self, now: Instant) {
        if self.talk.hears() || !self.talk.is_stopping() && self.talk.works() {
            self.alive.ends = false;
        }
        if self.talk.works() || !std::mem::take(&mut self.alive.ends) || self.next.agent != Agent::Ready {
            return;
        }
        log::info!("agent: told to end what it left, as they stopped it");
        let acts = self.talk.ends_left(acting::STOPPED.into(), now);
        self.act(acts);
    }

    /// The agent gave a sign.
    pub(super) fn is_there(&mut self) {
        self.alive.tries = 0;
    }
}
