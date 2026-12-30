//! What is for it, of what is said near it: everything, what follows its
//! name, or only what is said while its key is held. In a call, it keeps quiet
//! by itself. While notes are taken in a room, it answers to its name, in
//! writing.

use super::*;
use crate::{attention::Attention, name::Name, notes::saying, settings::Listens};
use speech::hearing::Called;

/// How long the last word may still come once the key is let go of: a little
/// more than it is waited for.
const LAST_WORD: Duration = Duration::from_millis(400);

/// What the hearing goes by to tell what is for it.
#[derive(Default)]
struct Known {
    /// It does something that can be stopped.
    stops: AtomicBool,
    /// Its name may be its own voice's.
    own_voice: AtomicBool,
    /// Notes are taken in the room: a word that may be another is for them.
    in_a_room: AtomicBool,
}

#[derive(Default)]
pub(super) struct Attending {
    attention: Attention,
    /// It wakes at its name only.
    dozes: bool,
    known: Arc<Known>,
    /// The user is in a call, or notes are taken.
    among_others: bool,
    /// They are in a call.
    in_a_call: bool,
    /// Notes are taken of what is said in the room.
    in_a_room: bool,
    /// The user is asked who is with them.
    asks_who: bool,
    /// It was muted for that, and not by the user.
    by_itself: bool,
    /// Until when the user still talks to it, the key let go of.
    ends: Option<Instant>,
}

impl Attending {
    /// Whether what is heard may be the voice itself.
    pub fn may_be_its_voice(&self, now: Instant) -> bool {
        self.attention.may_be_its_voice(now)
    }

    pub fn heard(&mut self, heard: &Heard, now: Instant) {
        self.attention.heard(heard, now);
    }

    /// Whether the key was just let go of: what was said with it still comes.
    pub fn lets_go(&self) -> bool {
        self.ends.is_some()
    }

    /// Whether what they just said came with its name, or after it alone.
    pub fn was_called(&mut self) -> bool {
        self.attention.was_called()
    }
}

impl Running {
    /// Looks at whether it listens, as the user, their call and the
    /// conversation are now.
    pub(super) fn attends(&mut self, now: Instant) {
        let of = (self.attending.among_others, self.attending.in_a_call, self.attending.in_a_room);
        if (self.is_among_others(), self.next.in_call, self.is_in_a_room()) != of {
            self.others_come_or_go();
        }
        if let Some(audio) = &self.audio {
            audio.minds(!self.next.muted);
        }
        if self.attending.ends.take_if(|at| *at <= now).is_some() {
            self.noting.aside(false);
        }
        let named = self.is_named();
        let asks_who = self.asks_who();
        let is = &mut self.attending;
        let busy = self.talk.works() || self.talk.speaking();
        // What they are shown to do, they may ask about.
        let asks = self.talk.asks() || self.talk.asked_last() || self.talk.is_teaching();
        is.attention.is_named(named);
        is.attention.goes(asks, now);
        if named && self.talk.speaking() {
            let says = Name::new(&self.settings.name).is_in(&self.talk.said().join(" "));
            if says {
                is.attention.says_its_name(now);
            }
        }
        is.known.stops.store(busy, Ordering::Relaxed);
        is.known.in_a_room.store(is.in_a_room, Ordering::Relaxed);
        is.known.own_voice.store(is.attention.may_be_its_voice(now), Ordering::Relaxed);
        let dozes = named && !is.attention.is_awake(now);
        if (dozes, asks_who) != (is.dozes, is.asks_who) {
            (is.dozes, is.asks_who) = (dozes, asks_who);
            self.hear(Listen::Called(self.called()));
        }
        self.next.dozes = !self.next.muted
            && !self.next.held
            && (dozes || self.settings.listens == Listens::Held);
    }

    /// When to look again, if nothing happens.
    pub(super) fn attends_at(&self, now: Instant) -> Option<Instant> {
        let named = self.is_named();
        let dozes = self.attending.attention.due(now).filter(|_| named);
        dozes.into_iter().chain(self.attending.ends).min()
    }

    /// Whether it is to be called by its name: in a room, what is said is for the
    /// others.
    fn is_named(&self) -> bool {
        match self.settings.listens {
            Listens::Named => true,
            Listens::Always => self.is_in_a_room(),
            Listens::Held => false,
        }
    }

    /// Whether others would hear what it says, or it would be written down
    /// with the rest: for a lecture or a video too.
    pub(super) fn is_among_others(&self) -> bool {
        self.next.in_call || self.noting.takes()
    }

    /// What tells the words that are for it, while it dozes. What it works on
    /// is stopped without its name: who is in a hurry has no time for it.
    pub(super) fn called(&self) -> Option<Called> {
        if !self.attending.dozes {
            return None;
        }
        let (name, known) = (Name::new(&self.settings.name), self.attending.known.clone());
        let asks_who = self.attending.asks_who;
        Some(Arc::new(move |heard| {
            if asks_who && saying::with(heard, true).is_some() {
                return Some(heard.into());
            }
            if known.stops.load(Ordering::Relaxed) && approval::stops(heard) {
                return Some(heard.into());
            }
            let nearly = || (!known.in_a_room.load(Ordering::Relaxed) && name.is_nearly(heard)).then(|| heard.into());
            name.called(heard).or_else(nearly).filter(|_| !known.own_voice.load(Ordering::Relaxed))
        }))
    }

    /// Whether nothing is heard but what is said with the key held.
    pub(super) fn is_deaf(&self) -> bool {
        self.next.muted || self.settings.listens == Listens::Held
    }

    /// Whether it answers in writing. Among others it does by itself, unless
    /// the user asked to hear it since they are there.
    pub(super) fn writes(&self) -> bool {
        self.settings.writes || self.is_among_others() && !self.next.aloud || self.is_by_hand()
    }

    /// The user wants to hear its answers, whoever else does, or no longer. It
    /// is for as long as others are there: with none, the settings say it.
    pub(super) fn is_heard_by_all(&mut self, aloud: bool) {
        self.next.aloud = aloud && self.is_among_others();
        self.tell_reached();
        let switched = self.talk.writes(self.writes());
        self.act(switched);
        self.settle();
    }

    /// The settings the agent is to answer by.
    pub(super) fn answers(&self) -> Settings {
        Settings { writes: self.writes(), ..self.settings.clone() }
    }

    pub(super) fn mutes(&mut self, muted: bool) {
        // They want to be heard after all: the system has to let them.
        if !muted && self.is_by_hand() {
            self.opens_ear(Instant::now());
            return;
        }
        self.next.muted = muted;
        if muted {
            self.reads_no_more();
        }
        self.talk.muted(muted);
        self.hear(Listen::Muted(self.is_deaf()));
        self.attending.by_itself = false;
    }

    /// The key is pressed once: quiet, or listening again. What is under way
    /// behind goes on.
    pub(super) fn quiets(&mut self) -> Vec<Act> {
        if self.next.muted {
            self.mutes(false);
            return Vec::new();
        }
        let acts = self.talk.stop();
        // It hears nothing already, when only the key has it listen.
        if self.settings.listens != Listens::Held {
            self.mutes(true);
        }
        acts
    }

    /// The key is held, or let go of.
    pub(super) fn holds(&mut self, held: bool) {
        if held {
            self.reads_no_more();
        }
        self.next.held = held && self.hears();
        self.hear(Listen::Key(if held { Key::Held } else { Key::LetGo }));
        self.talks_aside(held, if held { Duration::ZERO } else { LAST_WORD });
    }

    /// What the user asks it isn't for the notes, to the last word.
    fn talks_aside(&mut self, aside: bool, lasts: Duration) {
        self.attending.ends = (!aside).then(|| Instant::now() + lasts);
        if aside {
            self.noting.aside(true);
        }
    }

    /// The key goes down, or was for something else than to talk.
    pub(super) fn presses(&mut self, down: bool) {
        self.next.held = false;
        self.hear(Listen::Key(if down { Key::Down } else { Key::Dropped }));
        // They may well speak before it is known to be held.
        self.talks_aside(down, Duration::ZERO);
    }

    /// A call or notes begin, or are over: it is quiet during a call, unless the
    /// user chooses otherwise. What it does goes on.
    fn others_come_or_go(&mut self) {
        self.attending.among_others = self.is_among_others();
        self.next.aloud &= self.attending.among_others;
        self.attending.in_a_room = self.is_in_a_room();
        let was_in_a_call = std::mem::replace(&mut self.attending.in_a_call, self.next.in_call);
        self.tell_reached();
        let switched = self.talk.writes(self.writes());
        self.act(switched);
        self.settle();
        if self.next.in_call {
            if !was_in_a_call && !self.next.muted {
                self.mutes(true);
                self.attending.by_itself = true;
            }
        } else if self.attending.by_itself {
            self.mutes(false);
        }
    }
}
