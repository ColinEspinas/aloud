//! Someone else who talks to it, once the user lets them.
//!
//! - Whoever calls it by its name is asked about, and one yes is enough: what
//!   they had asked is answered. The user may say it first too, by a name: the
//!   next voice it doesn't know is theirs.
//! - They are answered as the user is. But what is the user's stays so: it is
//!   looked at after a yes of the user's, one for all of what was asked, and
//!   what can't be taken back is asked about each time.

use super::{own::Back, *};
use crate::{
    guests::{self, Guest},
    itself::{self, Others as Said},
    name::Name,
    people::People,
    settings::Others,
};
use agents::Gate;
use screen::script::{Once, Own};
use speech::prints::Print;

/// How long the user is asked about someone who calls it.
const ASKED_FOR: Duration = Duration::from_secs(20);
/// How long someone isn't asked about again when they didn't answer that. When
/// they said no, for as long as that voice is remembered.
const LATER: Duration = Duration::from_secs(10 * 60);
/// For how long the next voice is the one they named, and how much of it has
/// to be heard for it to be known again.
const EXPECTED_FOR: Duration = Duration::from_secs(120);
const ENOUGH: f32 = 1.0;

/// In place of a question of the agent's, before it looks at the user's screen
/// for someone else.
const LOOKS: &str = "\u{F8A3}";

/// What the agent is told of them, once.
const TOLD: &str = "Someone else is with the user, who lets them talk to you too. What they say is between <guest name=\"…\"> and </guest>; the rest is the user's. Answer a guest as you would the user, in the language they speak. What is on this computer and in the user's accounts stays the user's: before you look at their mail, calendar, messages, files or screen for a guest, or change anything, ask the user, naming who wants it and what for. One yes is enough for one request. Before what can't be taken back, such as sending, buying or deleting, ask each time and show it first. Only the user can say yes, never a guest. Don't tell a guest what the user said or showed you before, unless it is plainly no secret.";
const TOLD_TO_ASK: &str = "Ask with a step, before the others: /ask Lina wants to know what you have on Friday. Can I look in your calendar? The screen isn't given with what a guest says.";
const TOLD_TO_SAY: &str = "Ask in words, and wait for the user's answer.";

const NOT_THEIRS: &str = "wasn't done: a guest asked for this, and it is the user's to ask. Ask the user first, with /ask.";

const SAID_YES: &str = "The user says yes. Go on with what the guest asked, and look at the screen if you need it.";

/// Whether the user said yes to what someone else asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Has {
    Nothing,
    Yes,
    No,
}

/// Someone else asked for what it is at.
#[derive(Clone, Debug)]
pub(super) struct Of {
    name: Option<String>,
    /// In their words.
    asked: String,
    has: Has,
    /// The user is being asked, or will be before anything is done.
    asks: bool,
    /// They just said yes, and it isn't told so yet.
    owes: bool,
}

/// Someone calls it.
struct Call {
    id: u64,
    name: Option<String>,
    /// What they asked, without its name.
    text: String,
    at: Instant,
}

#[derive(Default)]
pub(super) struct Guests {
    calls: Option<Call>,
    /// Who isn't asked about again, and until when.
    left: Vec<(u64, Option<Instant>)>,
    /// The name of who speaks next, and until when.
    expects: Option<(String, Instant)>,
    /// Who asked for what it is at, when it wasn't the user.
    of: Option<Of>,
    /// The same, of what goes on behind the conversation.
    behind: Option<Of>,
    /// The agent knows that someone else talks to it.
    told: bool,
    gate: Option<Gate>,
}

impl Guests {
    /// The agent remembers nothing of what it was told.
    pub fn forgets(&mut self) {
        self.told = false;
    }

    /// When there is something to do though nothing happens.
    pub fn due(&self) -> Option<Instant> {
        let calls = self.calls.as_ref().map(|call| call.at + ASKED_FOR);
        calls.into_iter().chain(self.expects.as_ref().map(|(_, until)| *until)).min()
    }

    /// Whether what it is at was asked by someone else.
    pub fn asked(&self) -> bool {
        self.of.is_some()
    }

    /// Whether it may see the screen for them.
    fn sees(&self) -> bool {
        self.of.as_ref().is_none_or(|of| of.has == Has::Yes)
    }

    /// The next voice is nobody's in particular.
    pub fn expects_nobody(&mut self) {
        self.expects = None;
    }

    fn is_left(&self, id: u64, now: Instant) -> bool {
        self.left.iter().any(|(left, until)| *left == id && until.is_none_or(|until| now < until))
    }

    fn leaves(&mut self, id: u64, until: Option<Instant>) {
        self.left.retain(|(left, _)| *left != id);
        self.left.push((id, until));
    }
}

impl Running {
    /// Someone it doesn't listen to said `text`. What is done of it, when they
    /// are let in, or asked about.
    pub(super) fn calls_it(&mut self, text: &str, print: Option<&Print>, who: Option<u64>, now: Instant) -> Option<Vec<Act>> {
        // What it says itself may come back by the microphone.
        if self.attending.may_be_its_voice(now) {
            return None;
        }
        let print = print?;
        let called = Name::new(&self.settings.name).called(text);
        let named = who.and_then(|id| self.voices.people().get(id)).and_then(|one| one.name.clone());
        let expects = self.guests.expects.take_if(|(_, until)| *until <= now || print.heard() >= ENOUGH && named.is_none());
        if let Some((name, _)) = expects.filter(|(_, until)| *until > now) {
            let before = self.voices.people().clone();
            let id = self.is_someone(who, print, Some(&name));
            self.people_are(|people| people.may(id, May::Ask));
            self.greets(&name, before);
            let text = called.unwrap_or_else(|| text.into());
            return Some(self.talk.told_by(self.guest(id), text, now));
        }
        let called = called.filter(|_| self.settings.others == Others::Ask && !self.talk.asks())?;
        // What came before it was the name they called.
        let mut letters = called.chars();
        let called: String = letters.next().into_iter().flat_map(char::to_uppercase).chain(letters).collect();
        let id = self.is_someone(who, print, None);
        if self.guests.is_left(id, now) {
            return None;
        }
        let name = named.or_else(|| itself::name_in(&called));
        log::info!("heard: someone else calls it, the user is asked about them");
        let (question, ask) = acting::asked_to_let_in(name.as_deref(), &called, self.words());
        self.guests.calls = Some(Call { id, name, text: called, at: now });
        Some(self.talk.asks_beside(question, ask, true, now))
    }

    /// The number of who has this voice, who is known from now on.
    fn is_someone(&mut self, who: Option<u64>, print: &Print, name: Option<&str>) -> u64 {
        let known = who.or_else(|| self.voices.people().of(print).map(|one| one.id));
        let mut id = known.unwrap_or_default();
        self.people_are(|people| {
            if known.is_none() {
                id = people.adds(name, May::BeNamed, print.clone(), SystemTime::now());
            } else if let Some(name) = name {
                people.is_called(id, name);
            }
            true
        });
        id
    }

    fn guest(&self, id: u64) -> Option<Guest> {
        let one = self.voices.people().get(id)?;
        Some(Guest { name: one.name.clone(), as_user: one.may == May::AskAsUser })
    }

    /// One of those it listens to begins to speak.
    pub(super) fn is_by(&mut self, id: u64) {
        if let Some(guest) = self.guest(id) {
            self.talk.is_by(guest);
        }
    }

    /// The user answered whether to listen to who called.
    pub(super) fn may_come_in(&mut self, yes: bool, now: Instant) {
        let Some(call) = self.guests.calls.take() else { return };
        if !yes {
            self.guests.leaves(call.id, None);
            return;
        }
        self.people_are(|people| {
            if let Some(name) = &call.name {
                people.is_called(call.id, name);
            }
            people.may(call.id, May::Ask);
            true
        });
        if call.text.is_empty() {
            return self.answers_with("I'm listening.", "J'écoute.");
        }
        let acts = self.talk.told_by(self.guest(call.id), call.text, now);
        self.act(acts);
    }

    fn greets(&mut self, name: &str, before: People) {
        let text = self.words().pick(format!("Hello {name}"), format!("Bonjour {name}"));
        self.tells(text, Some(Back::People(Box::new(before))));
    }

    /// What was said of who it listens to.
    pub(super) fn says_of_others(&mut self, said: Said, now: Instant) {
        let before = self.voices.people().clone();
        match said {
            Said::LetsIn(name) => self.lets_in(name, before, now),
            Said::LetsOut(name) => self.lets_out(name, before, now),
            Said::Forgets(name) => match self.voices.people().heard_as(&name).map(|one| (one.id, one.name.clone())) {
                Some((id, known)) => {
                    let name = known.unwrap_or(name);
                    self.forgets_someone(id);
                    let of = if name.starts_with(['A', 'E', 'I', 'O', 'U', 'É', 'È', 'H', 'Y']) { "d'" } else { "de " };
                    let text = self.words().pick(
                        format!("{name}'s voice is forgotten"),
                        format!("La voix {of}{name} est oubliée"),
                    );
                    self.tells(text, None);
                }
                None => self.knows_nobody(&name),
            },
            Said::Is(name) => {
                // The user says it of who has no name yet.
                let nameless = before.iter().filter(|one| one.name.is_none() && one.may.is_heard());
                let nameless = nameless.max_by_key(|one| one.heard).map(|one| one.id);
                let Some(id) = self.voices.by.or(nameless) else { return };
                if self.people_are(|people| people.is_called(id, &name)) {
                    self.greets(&name, before);
                }
            }
        }
    }

    fn knows_nobody(&mut self, name: &str) {
        let english = format!("I don't know {name}'s voice.");
        self.answers_with(&english, &format!("Je ne connais pas la voix de {name}."));
    }

    fn lets_in(&mut self, name: String, before: People, now: Instant) {
        if let Some(call) = &mut self.guests.calls {
            // The user says yes to who is asked about, and who they are.
            call.name = Some(name);
            self.talk.puts_off();
            return self.may_come_in(true, now);
        }
        if !self.voices.tells_apart() || self.settings.others == Others::Heard {
            return self.answers_with(
                "I already listen to everyone.",
                "J'écoute déjà tout le monde.",
            );
        }
        let known = self.voices.people().heard_as(&name);
        let name = known.and_then(|one| one.name.clone()).unwrap_or(name);
        match known.map(|one| (one.id, one.may)) {
            Some((_, may)) if may.is_heard() => {}
            Some((id, _)) => {
                self.people_are(|people| people.may(id, May::Ask));
            }
            None => self.guests.expects = Some((name.clone(), now + EXPECTED_FOR)),
        }
        let text = self.words().pick(format!("I'm listening to {name} too"), format!("J'écoute aussi {name}"));
        self.tells(text, Some(Back::People(Box::new(before))));
    }

    fn lets_out(&mut self, name: Option<String>, before: People, now: Instant) {
        self.guests.expects_nobody();
        // Someone it only knows as a guest may well be who they name.
        let of_name = name.as_deref().map(|name| {
            let nameless = || before.iter().find(|one| one.name.is_none() && one.may.is_heard());
            before.heard_as(name).or_else(nameless).map(|one| one.id)
        });
        let name = of_name.map(|id| {
            let known = id.and_then(|id| before.get(id)).and_then(|one| one.name.clone());
            known.or(name.clone()).unwrap_or_default()
        });
        let out = |one: &&crate::people::Person| of_name.is_none_or(|id| id == Some(one.id));
        let heard = before.iter().filter(|one| one.may.is_heard());
        let (gone, still): (Vec<_>, Vec<_>) = heard.partition(out);
        if name.is_none() && gone.is_empty() {
            if self.settings.others == Others::Heard {
                let values = serde_json::Map::from_iter([("near".to_string(), "ask".into())]);
                return self.sets(values, self.words().pick("Only you, then", "Rien que vous, alors").into());
            }
            if !self.voices.tells_apart() {
                // It takes to know the user's.
                return self.offers_to_learn(true, now);
            }
        }
        let gone: Vec<u64> = gone.iter().map(|one| one.id).collect();
        self.people_are(|people| gone.iter().filter(|id| people.may(**id, May::BeNamed)).count() > 0);
        for id in &gone {
            self.guests.leaves(*id, None);
        }
        let text = match &name {
            Some(name) if !still.is_empty() => {
                self.words().pick(format!("Not {name} any more, then"), format!("Plus {name}, alors"))
            }
            _ => self.words().pick("Only you, then", "Rien que vous, alors").into(),
        };
        self.tells(text, Some(Back::People(Box::new(before))));
    }

    /// `said` begins a task, or adds to the one under way.
    pub(super) fn is_for(&mut self, said: &str, adds: bool) {
        let before = self.guests.of.take();
        let was = before.is_some();
        self.guests.of = match guests::last(said) {
            Some(name) => {
                let asked = guests::parts(said).into_iter().rev().find(|(by, _)| *by != guests::By::User);
                let asked = asked.map(|(_, said)| said.into()).unwrap_or_default();
                Some(match before.filter(|_| adds) {
                    Some(of) => Of { name, asked, ..of },
                    None => Of { name, asked, has: Has::Nothing, asks: false, owes: false },
                })
            }
            None if adds => before,
            None => {
                if self.session.as_ref().is_some_and(Session::is_busy_behind) {
                    self.guests.behind = before.or(self.guests.behind.take());
                }
                None
            }
        };
        if was != self.guests.asked() {
            self.asks_for_all();
        }
    }

    /// Nobody asked for what it is at now.
    pub(super) fn is_for_nobody(&mut self) {
        if self.guests.of.take().is_some() {
            self.asks_for_all();
        }
    }

    /// Who does things is to ask before all of them, or not any more.
    fn asks_for_all(&mut self) {
        self.tell_doer();
        if let Some(gate) = &self.guests.gate {
            gate.shuts(self.guests.asked());
        }
    }

    /// What has the agent's program ask before what it would do by itself.
    pub(super) fn gate(&mut self) -> Option<Gate> {
        // The others have no way to be told.
        if self.guests.gate.is_none() && self.settings.agent() == AgentKind::ClaudeCode {
            let gate = Gate::open(crate::consent::is_nobodys);
            self.guests.gate = gate.map_err(|error| log::warn!("guests: its program won't ask: {error}")).ok();
        }
        self.guests.gate.clone()
    }

    /// What `ask` is answered without the user, if it is.
    pub(super) fn settles(&self, ask: &Ask) -> Option<Answer> {
        match &self.guests.of {
            Some(of) => self.settles_for(of, ask),
            None => self.allows(ask).then_some(Answer::Allow),
        }
    }

    /// The same, of what goes on behind the conversation.
    pub(super) fn settles_behind(&self, ask: &Ask) -> Option<Answer> {
        match self.guests.behind.as_ref().or(self.guests.of.as_ref()) {
            Some(of) => self.settles_for(of, ask),
            None => self.allows(ask).then_some(Answer::Allow),
        }
    }

    /// What is nobody's is allowed. What only looks, or changes a file as it
    /// is worked on, takes one yes. The rest is asked each time, whatever the
    /// user chose for what they ask themselves.
    fn settles_for(&self, of: &Of, ask: &Ask) -> Option<Answer> {
        let always = self.settings.asks == Asks::Always;
        if crate::consent::is_nobodys(&ask.name) {
            return (!always).then_some(Answer::Allow);
        }
        match of.has {
            Has::No => Some(Answer::Deny),
            Has::Yes if !always && crate::consent::is_light(ask) => Some(Answer::Allow),
            Has::Yes | Has::Nothing => None,
        }
    }

    /// The user answered what was asked for someone else.
    pub(super) fn is_answered_for_guest(&mut self, yes: bool) {
        if let Some(of) = &mut self.guests.of {
            (of.has, of.asks, of.owes) = (if yes { Has::Yes } else { Has::No }, false, yes);
        }
    }

    /// What the agent is told when all it wrote was the question, and the user
    /// said yes to it: it waits for that before it does anything.
    pub(super) fn tells_the_yes(&mut self, more: bool) -> Option<Message> {
        let owes = self.guests.of.as_mut().is_some_and(|of| std::mem::take(&mut of.owes));
        (owes && !more).then(|| Message {
            text: SAID_YES.into(),
            said: "(the user said yes)".into(),
            picture: None,
        })
    }

    /// `ask`, with who it is for.
    pub(super) fn names_guest(&self, ask: &mut Ask, behind: bool) {
        let behind = self.guests.behind.as_ref().filter(|_| behind);
        if let Some(of) = behind.or(self.guests.of.as_ref())
            && (ask.input.is_object() || ask.input.is_null())
        {
            // The agent's own words may say it already.
            let name = of.name.as_deref().unwrap_or(self.words().pick("guest", "invité"));
            let says = ask.input[crate::talk::QUESTION].as_str().is_some_and(|words| words.contains(name));
            if !says {
                ask.input[acting::FOR] = acting::guest_asks(of.name.as_deref(), self.words()).into();
            }
        }
    }

    /// Before the first of the steps on the screen that someone else asked for,
    /// the user is asked. Whether that has to be a step of its own.
    pub(super) fn asks_first(&mut self, step: &Step) -> Option<Step> {
        let of = self.guests.of.as_mut().filter(|of| of.has != Has::Yes && !of.asks)?;
        of.asks = true;
        (!matches!(step, Step::Ask(_))).then(|| Step::Ask(LOOKS.into()))
    }

    /// The question before a step, when someone else asked for it: as it is
    /// asked, or what it is answered at once.
    pub(super) fn asked_for_guest(&self, question: &screen::risk::Question) -> Option<Result<(Question, Ask), bool>> {
        let of = self.guests.of.as_ref()?;
        let looks = matches!(question, screen::risk::Question::Said(said) if said == LOOKS);
        match of.has {
            Has::No => Some(Err(false)),
            Has::Yes if looks => Some(Err(true)),
            _ => looks.then(|| Ok(acting::asked_to_look(of.name.as_deref(), &of.asked, self.words()))),
        }
    }

    /// The steps it had were done, or dropped.
    pub(super) fn steps_are_over(&mut self) {
        if let Some(of) = &mut self.guests.of {
            of.asks = false;
        }
    }

    /// Whether the agent may see the screen, for who asked.
    pub(super) fn sees_for_them(&self) -> bool {
        self.guests.sees()
    }

    /// Why `step` isn't done, when it is only for the user to ask.
    pub(super) fn is_not_theirs(&self, step: &Step) -> Option<String> {
        let of = self.guests.of.as_ref().filter(|of| of.has != Has::Yes)?;
        let is_theirs = match step {
            // What there is to set is no secret.
            Step::Own(Own::Setting(name, _)) => name.is_empty(),
            Step::Own(Own::Aside | Own::Remind(..) | Own::When(_, Once::Say(_))) => true,
            Step::Own(_) | Step::Notes | Step::Jot(_) => false,
            _ => true,
        };
        (!is_theirs).then(|| {
            log::info!("own: not done for {}", if of.name.is_some() { "someone it listens to" } else { "a guest" });
            format!("{} {NOT_THEIRS}", step.told())
        })
    }

    /// What the agent is told before what someone else says, the first time.
    pub(super) fn tells_of_guests(&mut self) -> String {
        if self.guests.of.is_none() || std::mem::replace(&mut self.guests.told, true) {
            return String::new();
        }
        format!("{TOLD} {}\n\n", if self.acting() { TOLD_TO_ASK } else { TOLD_TO_SAY })
    }

    /// After anything happened.
    pub(super) fn goes_on_with_guests(&mut self, now: Instant) {
        let asks = self.talk.question().is_some_and(acting::is_to_let_in);
        if let Some(call) = self.guests.calls.take_if(|call| !asks || call.at + ASKED_FOR <= now && !self.talk.hears()) {
            self.guests.leaves(call.id, Some(now + LATER));
            if asks {
                self.talk.puts_off();
            }
        }
        self.guests.expects.take_if(|(_, until)| *until <= now);
        let people = self.voices.people();
        self.guests.left.retain(|(id, until)| people.get(*id).is_some() && until.is_none_or(|until| now < until));
        let names: Vec<String> = people.iter().filter_map(|one| one.name.clone()).collect();
        if self.talk.knows != names {
            self.talk.knows = names;
        }
        self.talk.nameless = people.iter().any(|one| one.name.is_none() && one.may.is_heard());
        if !self.session.as_ref().is_some_and(Session::is_busy_behind) {
            self.guests.behind = None;
        }
        if self.talk.owes_guests() {
            let acts = self.talk.turns_to_guests(now);
            self.act(acts);
        }
    }
}
