//! What waits for a yes. Every question has the same form: what is asked and
//! its two answers are the first line, always in the same place, and what
//! there is to read before answering unfolds under it.

use super::{Pill, bar, card::Pops, learns, one::tall};
use crate::{legible, words};
use agents::{Answer, Ask};
use conversation::{Command, Settings, engine::Shown, talk::QUESTION, under_way::Peek};
use fndn::{
    ActiveTheme as _, Button, ButtonSize, ButtonVariant, Checkbox, Icon, IconName, ScrollArea, tokens,
};
use gpui::{
    AnyElement, Context, FontWeight, InteractiveElement as _, IntoElement as _, ParentElement as _, Role,
    StatefulInteractiveElement as _, Styled as _, div, prelude::FluentBuilder as _, px,
};
use serde_json::Value;
use speech::Language;
use std::time::Duration;

/// The room a command takes: it scrolls, for all of it to be read before it
/// is allowed.
const TALLEST: f32 = 160.;
/// The most characters of it that can be laid out at once.
const MOST: usize = 20_000;
/// How long a question is there before an answer to it is one: its answers come
/// where another button may have been, that was about to be pressed.
const UNREAD: Duration = Duration::from_millis(400);

/// What is given with a question whose answers have other words: a window is to
/// be brought to the front.
const FRONT: &str = "front";
/// The user's voice may be learnt: what downloads meanwhile is under it.
const LEARNS: &str = "learns";
/// What it is for, which the words said out loud end with.
const WHY: &str = "why";
/// What someone else said, that it is about; and who asks for it, when that
/// isn't the user.
const SAID: &str = "said";
const FOR: &str = "for";
/// Who is asked about, with the words that say it was them.
const WHO: &str = "who";
/// The room for a name before these words, and for a long one.
const NAMED: (f32, f32) = (44., 92.);

/// The picture of the window it is about, at the most.
pub const PICTURE: (f32, f32) = (bar::ONE - bar::TO_WORDS - AFTER, 132.);
/// What is left at the right of what there is to read.
const AFTER: f32 = 10.;

/// What the tool is given that the user is to read: the command as it will
/// be run, or what it is about.
pub fn detail(input: &Value) -> Option<String> {
    let said = ["command", "file_path", "path", "url", "query", "pattern"]
        .into_iter()
        .find_map(|name| input.get(name)?.as_str())?;
    let mut detail: String = said.chars().take(MOST).collect();
    if detail.len() < said.len() {
        detail.push('…');
    }
    Some(detail)
}

/// `what` it is to do, as a question.
fn asked(what: &str, language: Language) -> String {
    match what.trim().trim_end_matches(['.', '…', ':', ' ']) {
        "" => language.pick("Can I do this?", "Je peux le faire ?").into(),
        what if what.ends_with('?') => what.into(),
        what => format!("{what}{}", language.pick("?", " ?")),
    }
}

/// Whether what is asked can't be undone, when it doesn't say so itself.
fn is_gone(ask: &Ask, title: &str) -> bool {
    let title = title.to_lowercase();
    let says = |words: &[&str]| words.iter().any(|word| title.contains(word));
    if says(&["undone", "irrevers", "irrévers"]) {
        return false;
    }
    let for_good = says(&["for good", "permanently", "forever", "définitiv", "pour de bon", "pour toujours"]);
    ask.kind == "delete"
        || ask.input.get("command").and_then(Value::as_str).is_some_and(deletes)
        || for_good && says(&["delet", "remov", "eras", "supprim", "effac"])
        || empties(&title)
}

/// Whether the bin is what is emptied, and not where something empty goes.
fn empties(title: &str) -> bool {
    let mut words = title.split(|letter: char| !letter.is_alphanumeric()).filter(|word| !word.is_empty());
    while let Some(word) = words.next() {
        if ["empty", "emptying", "vider", "vide"].contains(&word) {
            let mut after = words.clone().skip_while(|word| ["the", "your", "my", "la", "votre", "ma"].contains(word));
            if after.next().is_some_and(|word| ["trash", "recycle", "bin", "corbeille"].contains(&word)) {
                return true;
            }
        }
    }
    false
}

/// Whether a line of commands deletes files: none of these puts them in the
/// bin.
fn deletes(line: &str) -> bool {
    const DELETES: [&str; 9] =
        ["rm", "del", "erase", "rd", "rmdir", "ri", "remove-item", "unlink", "shred"];
    const BEFORE: [&str; 4] = ["sudo", "doas", "xargs", "command"];
    line.split([';', '|', '&', '\n', '(', '{', '`']).any(|one| {
        let mut words = one.split_whitespace();
        let first = words.find(|word| !BEFORE.contains(word) && !word.starts_with('-'));
        first.is_some_and(|name| DELETES.contains(&name.to_lowercase().as_str()))
            || first == Some("find") && words.any(|word| word == "-delete")
    })
}

/// Why someone may be called that: what they were asked by name, and what they
/// answered.
#[derive(Clone, Debug, PartialEq)]
struct Clue {
    name: String,
    said: String,
}

/// Those of what is asked, when it is about who spoke.
fn clues(input: &Value, language: Language) -> Vec<Clue> {
    let quoted = |words: &str| match language {
        Language::English => format!("“{words}”"),
        Language::French => format!("«\u{a0}{words}\u{a0}»"),
    };
    let of = |one: &Value| {
        let given = |name: &str| one.get(name).and_then(Value::as_str).map(str::trim).filter(|words| !words.is_empty());
        let said: Vec<String> = [given("asked"), given("said")].into_iter().flatten().map(quoted).collect();
        Some(Clue { name: given("name")?.into(), said: said.join(" ") })
    };
    input.get(WHO).and_then(Value::as_array).into_iter().flatten().filter_map(of).collect()
}

/// What is asked.
#[derive(Clone, Debug, PartialEq)]
pub struct Approval {
    pub title: String,
    /// A sentence about it.
    text: Option<String>,
    detail: Option<String>,
    clues: Vec<Clue>,
    /// It can't be undone.
    gone: bool,
    /// It can be allowed for good.
    lasting: bool,
    /// It can wait: it is asked again later, and isn't refused.
    waits: bool,
    /// Which of what is under way asks it, and what it sees of its window.
    by: Option<u64>,
    peek: Option<Peek>,
    /// Who asks, for who doesn't see that something waits.
    who: String,
    /// What it waits with, and how much of that is there.
    pub comes: Option<Option<f32>>,
}

impl Approval {
    /// Whether it is the same one, seen a moment later.
    pub fn is_as(&self, other: &Self) -> bool {
        let bare = |one: &Self| Self { peek: None, comes: None, ..one.clone() };
        bare(self) == bare(other)
    }

    /// All of its words, for who doesn't see it: that it waits for an answer
    /// too, which its two buttons say to the others.
    pub fn read(&self, language: Language) -> String {
        let gone = self.gone.then(|| cant_be_undone(language));
        let clues: Vec<String> = self.clues.iter().map(|clue| format!("{}: {}", clue.name, clue.said)).collect();
        let parts = [Some(self.title.as_str()), self.text.as_deref(), self.detail.as_deref()];
        let parts = parts.into_iter().chain(clues.iter().map(|clue| Some(clue.as_str()))).chain([gone, Some(&self.who)]);
        parts.flatten().collect::<Vec<_>>().join("\n")
    }

    /// What there is to read before answering.
    fn reads(&self) -> bool {
        self.text.is_some()
            || self.detail.is_some()
            || !self.clues.is_empty()
            || self.peek.is_some()
            || self.gone
            || self.leaves()
    }

    /// Whether there is something else to press than its answers.
    fn leaves(&self) -> bool {
        self.lasting || self.by.is_some()
    }

    pub fn of(shown: &Shown, settings: &Settings) -> Option<Self> {
        let (ask, lasting) = shown.view.asked.as_ref()?;
        let language = settings.manner.language;
        let agent = settings.agent().name();
        let given = |name: &str| ask.input.get(name).and_then(Value::as_str);
        let what = given("description").filter(|what| !what.trim().is_empty());
        // What asks is at something else than the conversation: what about.
        let by = shown.asks_for.and_then(|id| shown.under_way.iter().find(|one| one.id == id));
        let name = by.map(|one| one.name.clone());
        let front = given(FRONT).is_some();
        let (title, text) = match (given(QUESTION), given("command")) {
            _ if front => {
                let title = language.pick("Bring the window to the front?", "Mettre la fenêtre devant ?");
                (title.to_string(), None)
            }
            (Some(question), _) if given(WHY).is_some() => {
                let why = given(WHY).unwrap_or_default();
                let title = question.strip_suffix(why).unwrap_or(question);
                let text = given(SAID).map_or(why.to_string(), |said| format!("{said} {why}"));
                // As a title is written.
                (title.trim_end().trim_end_matches('.').to_string(), Some(text))
            }
            (Some(question), _) => {
                (question.to_string(), what.filter(|what| *what != question).map(String::from).or(name))
            }
            // The name of a command is the command: it is under what it is for.
            (_, Some(_)) => {
                let runs = language.pick("Run this command", "Lancer cette commande");
                (asked(what.unwrap_or(runs), language), name)
            }
            _ => {
                let tool = words::tool(&ask.tool);
                (asked(&tool, language), what.filter(|what| *what != tool).map(String::from).or(name))
            }
        };
        let title = match given(FOR) {
            Some(guest) => format!("{title} {guest}"),
            None => title,
        };
        let who = match (settings.approves_aloud && !shown.muted, language) {
            (true, Language::English) => format!("{agent} is asking. You can say yes or no."),
            (true, Language::French) => {
                format!("{agent} le demande. Vous pouvez dire oui ou non.")
            }
            (false, Language::English) => format!("{agent} is asking."),
            (false, Language::French) => format!("{agent} le demande."),
        };
        // Yes shows the window already.
        let by = shown.asks_for.filter(|_| !front);
        Some(Self {
            comes: ask.input.get(LEARNS).and_then(|_| learns::comes(shown)),
            gone: is_gone(ask, &title),
            // A question mark is never alone on its line.
            title: title.replace(" ?", "\u{a0}?"),
            text,
            detail: detail(&ask.input),
            clues: clues(&ask.input, language),
            lasting: *lasting,
            waits: front,
            by,
            peek: shown.peek.clone().filter(|peek| Some(peek.id) == by),
            who,
        })
    }
}

fn cant_be_undone(language: Language) -> &'static str {
    language.pick("This can't be undone.", "C'est irréversible.")
}

impl Pill {
    /// Answers what is asked.
    pub(super) fn answers(&mut self, answer: Answer, cx: &gpui::App) {
        let answer = if answer == Answer::Allow && self.always {
            Answer::AlwaysAllow
        } else {
            answer
        };
        self.home.read(cx).tell(Command::Answer(answer));
        #[cfg(feature = "pictures")]
        self.answers.set(Some(answer));
        // The keyboard is for the program the user was in again.
        self.gives_keys_back();
    }

    /// One of its answers is pressed.
    fn is_answered(&mut self, answer: Answer, cx: &gpui::App) {
        if self.now().saturating_duration_since(self.asked) >= UNREAD {
            self.answers(answer, cx);
        }
    }

    pub(super) fn question(&self, asked: &Approval, pops: &Pops, cx: &mut Context<Self>) -> AnyElement {
        let language = self.home.read(cx).language();
        let live = pops.live;
        let answer = |answer: Answer| {
            cx.listener(move |pill: &mut Self, _: &gpui::ClickEvent, _, cx| {
                if live {
                    pill.is_answered(answer, cx);
                }
            })
        };
        let no = if asked.waits { language.pick("Later", "Plus tard") } else { language.pick("No", "Non") };
        let answers = div()
            .flex()
            .gap(px(tokens::SPACE_1))
            .child(
                Button::new("no")
                    .label(no)
                    .variant(ButtonVariant::Ghost)
                    .size(ButtonSize::Sm)
                    .on_click(answer(Answer::Deny)),
            )
            .child(
                legible::yes(Button::new("yes"), cx.theme())
                    .label(language.pick("Yes", "Oui"))
                    .size(ButtonSize::Sm)
                    .on_click(answer(Answer::Allow)),
            );
        let title = div()
            .py(px(4.))
            .text_size(px(tokens::TEXT_SM))
            .line_height(px(20.))
            .font_weight(FontWeight::MEDIUM)
            .child(asked.title.clone());
        div()
            .id("question")
            // Which question it is that they answer is heard with them.
            .role(Role::Group)
            .aria_label(asked.title.clone())
            .w(px(bar::ONE))
            .child(
                div()
                    .flex()
                    .items_start()
                    .gap(px(tokens::SPACE_2))
                    .p(px(4.))
                    .pl(px(bar::TO_WORDS))
                    .child(div().flex_1().min_w_0().child(pops.part(0, title)))
                    .child(div().flex_none().child(pops.pressed(1, answers))),
            )
            .when(asked.reads(), |all| all.child(self.reads(asked, pops, cx)))
            .when_some(asked.comes, |all, comes| all.child(self.comes(comes, 3, pops, cx)))
            .into_any_element()
    }

    /// What there is to read under the question, one after the other.
    fn reads(&self, asked: &Approval, pops: &Pops, cx: &mut Context<Self>) -> AnyElement {
        let (colors, mono) = (cx.theme().colors(), cx.theme().mono_family());
        let language = self.home.read(cx).language();
        // They come after the question and its answers.
        let mut part = 1;
        let mut next = || {
            part += 1;
            part
        };
        div()
            .flex()
            .flex_col()
            .gap(px(tokens::SPACE_2))
            .pl(px(bar::TO_WORDS))
            .pr(px(AFTER))
            .pt(px(2.))
            .pb(px(12.))
            .text_size(px(tokens::TEXT_SM))
            .line_height(px(19.5))
            .when_some(asked.text.clone(), |all, text| {
                all.child(pops.part(next(), div().text_color(colors.ink_2).child(text)))
            })
            .when(!asked.clues.is_empty(), |all| {
                let longest = asked.clues.iter().map(|clue| clue.name.chars().count()).max().unwrap_or(0);
                let named = (longest as f32 * 7.5).clamp(NAMED.0, NAMED.1);
                let clues = asked.clues.iter().map(|clue| {
                    let name = div().flex_none().w(px(named)).pr(px(tokens::SPACE_1)).truncate();
                    let name = name.font_weight(FontWeight::MEDIUM).child(clue.name.clone());
                    let said = div().flex_1().min_w_0().line_clamp(3).text_color(colors.ink_2).child(clue.said.clone());
                    div().flex().child(name).child(said)
                });
                all.child(pops.part(next(), div().flex().flex_col().gap(px(tokens::SPACE_1)).children(clues)))
            })
            .when_some(asked.detail.clone(), |all, detail| {
                let reading = &self.reading;
                let detail = div().px(px(10.)).py(px(tokens::SPACE_2)).child(detail);
                let area = div()
                    .id("command")
                    .max_h(px(TALLEST))
                    .overflow_y_scroll()
                    .track_scroll(reading)
                    .child(detail);
                let area = ScrollArea::element("command-area", area).tracking(reading);
                let inside = div()
                    .w_full()
                    .rounded(px(tokens::RADIUS_CONTROL))
                    .bg(colors.inset)
                    .font_family(mono)
                    .text_size(px(tokens::TEXT_XS))
                    .line_height(px(20.))
                    .child(Self::keeps(area, Some(super::SCROLLS), cx));
                all.child(pops.pressed(next(), inside))
            })
            .when_some(asked.peek.as_ref(), |all, peek| {
                all.child(pops.part(next(), self.picture(Some(peek), PICTURE.0, tall(peek, PICTURE), cx)))
            })
            .when(asked.gone, |all| {
                let warns = div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .child(Icon::new(IconName::Warning).size(px(14.)).color(colors.red))
                    .child(cant_be_undone(language));
                all.child(pops.part(next(), warns))
            })
            .when(asked.leaves(), |all| all.child(pops.part(next(), self.leaves(asked, pops.live, cx))))
            .into_any_element()
    }

    /// What there is to press besides its answers.
    fn leaves(&self, asked: &Approval, live: bool, cx: &mut Context<Self>) -> AnyElement {
        let language = self.home.read(cx).language();
        let always = asked.lasting.then(|| {
            let pill = cx.entity().downgrade();
            Checkbox::new("always", self.always)
                .label(language.pick("Always", "Toujours"))
                .on_change(move |always, _, cx| {
                    let _ = pill.update(cx, |pill, cx| {
                        pill.always = always;
                        cx.notify();
                    });
                })
        });
        let shows = asked.by.map(|by| {
            Button::new("show-me")
                .label(words::show_me(language))
                .variant(ButtonVariant::Ghost)
                .size(ButtonSize::Sm)
                .on_click(cx.listener(move |pill, _, _, cx| {
                    if live {
                        pill.shows_me(by, cx);
                    }
                }))
        });
        div()
            .flex()
            .items_center()
            .gap(px(tokens::SPACE_3))
            .min_h(px(20.))
            .children(always.map(|always| div().occlude().child(always)))
            // Its words are under the others.
            .children(shows.map(|shows| div().ml(px(-12.)).occlude().child(shows)))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn ask(input: Value) -> Ask {
        Ask { tool: String::new(), input, kind: String::new(), name: String::new() }
    }

    fn of(ask: Ask, language: Language) -> Approval {
        let mut shown = Shown::default();
        shown.view.asked = Some((ask, false));
        let mut settings = Settings::default();
        settings.manner.language = language;
        Approval::of(&shown, &settings).expect("a question")
    }

    #[test]
    fn what_work_behind_asks_says_what_it_is_about() {
        use conversation::under_way::{Stands, UnderWay, What};
        let mut shown = Shown::default();
        let mut asks = |input| {
            shown.view.asked = Some((ask(input), false));
            shown.asks_for = Some(3);
            shown.peek = Some(Peek { id: 3, wide: 1, high: 1, pixels: vec![0; 4].into() });
            shown.under_way = vec![UnderWay {
                id: 3,
                what: What::Behind { window: "Registration".into() },
                name: "Filling in the form".into(),
                now: String::new(),
                far: None,
                stands: Stands::Asks,
            }];
            Approval::of(&shown, &Settings::default()).expect("a question")
        };
        let bare = asks(json!({ QUESTION: "Send the registration?" }));
        assert_eq!((bare.text.as_deref(), bare.by), (Some("Filling in the form"), Some(3)));
        assert!(bare.peek.is_some());
        let full = asks(json!({ QUESTION: "Send it?", "description": "Milo, 120 a year." }));
        assert_eq!(full.text.as_deref(), Some("Milo, 120 a year."));
        // The window it needs is a line, in the same words whatever it is: yes
        // shows it, and no is only for now.
        let front = asks(json!({ QUESTION: "The form: can I bring it up?", FRONT: "Registration" }));
        assert_eq!(front.title, "Bring the window to the front?");
        assert!(front.waits && !front.reads());
    }

    #[test]
    fn who_calls_and_who_asks_is_said() {
        let calls = json!({
            QUESTION: "Lina is calling me. Shall I listen to Lina too?",
            WHY: "Shall I listen to Lina too?",
            SAID: "“What time is it?”",
        });
        let calls = of(ask(calls), Language::English);
        assert_eq!(calls.title, "Lina is calling me");
        assert_eq!(calls.text.as_deref(), Some("“What time is it?” Shall I listen to Lina too?"));
        let sends = json!({ QUESTION: "Send this to Tom?", FOR: "Lina asks" });
        assert_eq!(of(ask(sends), Language::English).title, "Send this to Tom? Lina asks");
        let runs = json!({ "command": "dir", "description": "Lister les fichiers", FOR: "Lina le demande" });
        assert_eq!(of(ask(runs), Language::French).title, "Lister les fichiers\u{a0}? Lina le demande");
    }

    #[test]
    fn whatever_is_asked_is_a_question() {
        let run = |what: &str| ask(json!({ "command": "cargo test", "description": what }));
        let edit = Ask { tool: "Write `notes.md`".into(), ..ask(json!({ "file_path": "/home/me/notes.md" })) };
        for (ask, english, french) in [
            (run("Run the parser's tests."), "Run the parser's tests?", "Run the parser's tests\u{a0}?"),
            (run("Shall I test it?"), "Shall I test it?", "Shall I test it?"),
            (run(" "), "Run this command?", "Lancer cette commande\u{a0}?"),
            (edit, "Write notes.md?", "Write notes.md\u{a0}?"),
            (ask(Value::Null), "Can I do this?", "Je peux le faire\u{a0}?"),
        ] {
            assert_eq!(of(ask.clone(), Language::English).title, english);
            assert_eq!(of(ask, Language::French).title, french);
        }
        // What there is to read is under it.
        let runs = of(run("Run the tests"), Language::English);
        assert_eq!((runs.detail.as_deref(), runs.text), (Some("cargo test"), None));
        // The rest of what is said out loud too, before the system asks for
        // the same.
        let needs = json!({ "needs": "screen", WHY: "macOS will reopen Aloud.", QUESTION: "Can I see your screen? macOS will reopen Aloud." });
        let needs = of(ask(needs), Language::English);
        assert_eq!((needs.title.as_str(), needs.text.as_deref()), ("Can I see your screen?", Some("macOS will reopen Aloud.")));
    }

    #[test]
    fn who_it_was_is_asked_with_the_words_that_say_so() {
        let input = json!({ QUESTION: "Was that Lina and Tom?", WHO: [
            { "name": "Lina", "asked": "Lina, can you order the chairs?", "said": "Yes, today." },
            // They said it themselves.
            { "name": "Tom", "asked": "", "said": "This is Tom." },
        ] });
        let asks = of(ask(input.clone()), Language::English);
        assert_eq!(asks.title, "Was that Lina and Tom?");
        assert!(asks.reads() && !asks.gone && !asks.leaves());
        let read = asks.read(Language::English);
        assert!(read.contains("\nLina: “Lina, can you order the chairs?” “Yes, today.”\nTom: “This is Tom.”\n"), "{read}");
        assert_eq!(of(ask(input), Language::French).clues[1].said, "«\u{a0}This is Tom.\u{a0}»");
        assert!(clues(&json!({ WHO: "nobody" }), Language::English).is_empty());
    }

    #[test]
    fn what_can_t_be_undone_says_so() {
        let question = |words: &str| ask(json!({ QUESTION: words }));
        let command = |line: &str| ask(json!({ "command": line }));
        for ask in [
            question("Can I delete this for good?"),
            question("Je peux supprimer ceci définitivement ?"),
            question("Vider la corbeille ?"),
            question("Can I empty the Recycle Bin?"),
            command("rm -rf build"),
            command("cd a && sudo rm -r b"),
            command("Get-ChildItem *.log | Remove-Item"),
            command("find . -name '*.log' -print0 | xargs -0 rm"),
            command("find . -name '*.log' -delete"),
            Ask { kind: "delete".into(), ..ask(json!({ "file_path": "/home/me/notes.md" })) },
        ] {
            assert!(of(ask.clone(), Language::French).gone, "{ask:?}");
        }
        for ask in [
            // It may be in the bin.
            question("Delete the three drafts?"),
            question("Move video.mp4 to the recycle bin?"),
            question("Put the empty folder in the trash?"),
            question("Send it for good?"),
            question("It says: This can't be undone. Can I press Delete for good?"),
            command("git rm a.txt"),
            command("docker run --rm a"),
            command("echo rm"),
        ] {
            assert!(!of(ask.clone(), Language::English).gone, "{ask:?}");
        }
    }

    #[test]
    fn who_doesn_t_see_it_is_told_that_it_waits() {
        for language in Language::ALL {
            let asked = of(ask(json!({ "command": "rm a.txt", "description": "Delete it" })), language);
            let read = asked.read(language);
            let parts: Vec<&str> = read.lines().collect();
            assert_eq!(parts[..3], [asked.title.as_str(), "rm a.txt", cant_be_undone(language)]);
            assert!(parts[3].starts_with("Claude "), "{read}");
        }
    }

    #[test]
    fn the_command_is_shown_as_it_will_be_run() {
        assert_eq!(
            detail(&json!({ "description": "Lists", "command": "ls -a" })).as_deref(),
            Some("ls -a")
        );
        assert_eq!(detail(&json!({ "other": 1 })), None);
        let long = detail(&json!({ "command": "é".repeat(MOST + 7) })).expect("some");
        assert_eq!(long.chars().count(), MOST + 1);
    }
}
