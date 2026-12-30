//! The one card: the field to write in, what is under way, the last of what
//! was before, and at its foot the microphone, how it answers and the way to
//! the window. It is the same whatever goes on; what is pressed in it opens
//! there.

use super::{Pill, approval::Approval, bar, card::Pops};
use crate::{
    legible,
    window::{Page, titled, when},
    words,
};
use conversation::{
    Command,
    engine::Shown,
    library::{Entry, Of},
    notes::By,
    under_way::{Peek, Said, Stands, UnderWay, What},
};
use fndn::{
    ActiveTheme as _, Button, ButtonSize, ButtonVariant, Icon, IconName, focus, tabular_figures, tokens,
};
use gpui::{
    AnyElement, ClickEvent, Context, ElementId, Focusable as _, FontWeight, InteractiveElement as _,
    IntoElement as _, ParentElement as _, Role, SharedString, StatefulInteractiveElement as _,
    Styled as _, StyledImage as _, Window, div, img, prelude::FluentBuilder as _, px,
};
use jiff::Zoned;
use speech::Language;
use std::time::SystemTime;

/// How many of what is under way have their line, and of what was before.
const MOST: usize = 6;
const LAST: usize = 2;
/// How many lines of what is said while notes are taken.
const SAID: usize = 4;
/// How high a line is, and how far what it holds is from the edge of the card.
const HIGH: f32 = 32.;
const INSET: f32 = 14.;
/// What is under the name of a line that is open begins there.
const UNDER: f32 = 38.;
/// How wide the picture of a window is, and how high at the most.
pub const PICTURE: (f32, f32) = (150., 112.);
/// The room for who said something: "You" and "Voice 3" fit, and a name that
/// is longer has more, up to a point.
const NAMED: (f32, f32) = (56., 92.);
/// The room a line keeps for the button at its end.
const AT_END: f32 = 28.;

/// What a line is of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Behind,
    Watch,
    Reminder,
    Lesson,
    /// Notes being taken.
    Notes,
    /// The same, once nothing is heard any more.
    Written,
    Done,
    Meeting,
    Conversation,
}

/// What ends one of what is under way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ends {
    Stop,
    /// It is only waited for, or is over.
    Forget,
}

/// What pressing a line does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Press {
    /// It opens there, or closes.
    Opens(u64),
    ShowsMe(u64),
    /// The window opens on it.
    Window(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub key: Key,
    pub kind: Kind,
    pub name: String,
    /// How far it is, or when it was.
    pub far: String,
    pub ends: Option<(u64, Ends)>,
    pub press: Option<Press>,
    pub open: bool,
}

/// Tells one part from the others, however it changes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Key {
    Asks,
    Field,
    Title(Title),
    UnderWay(u64),
    Before(String),
    Works(u64),
    Said(SystemTime, bool),
    Trouble,
    Wrote,
    Foot,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Title {
    UnderWay,
    Earlier,
}

/// What it is made of, from top to bottom.
#[derive(Clone, Debug, PartialEq)]
pub enum Part {
    /// What waits for a yes, over the field: it is where it would be without
    /// it.
    Asks(Approval),
    /// The field to write in. While notes are looked at, what is written goes
    /// to them.
    Field { jots: bool },
    Title(Title),
    Line(Line),
    /// What work behind sees, and is at.
    Works { id: u64, now: String, peek: Option<Peek> },
    /// Something said while notes are taken.
    Said { at: SystemTime, long: String, by: By, named: f32, text: String },
    /// Why nothing more is written down.
    Trouble(String),
    /// What the user jotted down.
    Wrote(String),
    /// `hides`: the pill can be put away.
    Foot { hides: bool },
}

impl Part {
    pub fn key(&self) -> Key {
        match self {
            Self::Asks(_) => Key::Asks,
            Self::Field { .. } => Key::Field,
            Self::Title(title) => Key::Title(*title),
            Self::Line(line) => line.key.clone(),
            Self::Works { id, .. } => Key::Works(*id),
            // A name that comes changes who it is, and not the line.
            Self::Said { at, by, .. } => Key::Said(*at, *by == By::You),
            Self::Trouble(_) => Key::Trouble,
            Self::Wrote(_) => Key::Wrote,
            Self::Foot { .. } => Key::Foot,
        }
    }

    /// Which of the parts that come one after the other it comes with.
    fn comes(&self) -> u32 {
        match self {
            Self::Asks(_) | Self::Field { .. } => 0,
            Self::Title(Title::Earlier) => 2,
            Self::Line(line) if matches!(line.key, Key::Before(_)) => 2,
            Self::Foot { .. } => 3,
            _ => 1,
        }
    }
}

/// Whether what is said around the user is being written down.
pub fn takes_notes(shown: &Shown) -> bool {
    shown.under_way.iter().any(hears)
}

fn hears(one: &UnderWay) -> bool {
    matches!(one.what, What::Notes { .. }) && !matches!(one.stands, Stands::Ends | Stands::Done | Stands::Failed)
}

/// What is open as the card opens: the notes being taken, or work behind that
/// is alone.
pub fn opens_on(shown: &Shown) -> Option<u64> {
    let notes = shown.under_way.iter().find(|one| hears(one));
    let alone = match shown.under_way.as_slice() {
        [one] if matches!(one.what, What::Behind { .. }) => Some(one),
        _ => None,
    };
    notes.or(alone).map(|one| one.id)
}

pub fn steps(far: Option<(usize, usize)>, language: Language) -> Option<String> {
    let (at, of) = far?;
    Some(language.pick(format!("{at} of {of}"), format!("{at} sur {of}")))
}

fn day(at: SystemTime, clock: SystemTime, language: Language) -> String {
    Zoned::try_from(clock).map(|now| when::day(at, &now, language)).unwrap_or_default()
}

/// When it tells the user, with the day when that isn't today.
fn rings(at: SystemTime, clock: SystemTime, language: Language) -> String {
    let hour = when::hour(at);
    let date = |at: SystemTime| Zoned::try_from(at).ok().map(|at| at.date());
    match (date(at), date(clock)) {
        (Some(then), Some(today)) if then == today => hour,
        (Some(then), Some(today)) if today.tomorrow().is_ok_and(|next| next == then) => {
            format!("{} {hour}", language.pick("Tomorrow", "Demain"))
        }
        _ => format!("{} {hour}", day(at, clock, language)),
    }
}

impl Line {
    fn under_way(one: &UnderWay, opened: Option<u64>, clock: SystemTime, language: Language) -> Self {
        let kind = match (&one.what, one.stands) {
            (What::Notes { .. }, Stands::Ends) => Kind::Written,
            (_, Stands::Done) => Kind::Done,
            (What::Behind { .. }, _) => Kind::Behind,
            (What::Watch, _) => Kind::Watch,
            (What::Reminder { .. }, _) => Kind::Reminder,
            (What::Lesson, _) => Kind::Lesson,
            (What::Notes { .. }, _) => Kind::Notes,
        };
        let far = match (one.stands, &one.what) {
            (Stands::Asks, _) => language.pick("Waits for you", "Vous attend").into(),
            (Stands::GivesWay, _) => language.pick("Paused", "En pause").into(),
            (Stands::Failed, _) => language.pick("Failed", "Échec").into(),
            (Stands::Done | Stands::Ends, _) => String::new(),
            (Stands::Goes, What::Notes { since }) => when::counted(*since, clock),
            (Stands::Goes, What::Reminder { at }) => rings(*at, clock, language),
            (Stands::Goes, _) => steps(one.far, language).unwrap_or_default(),
        };
        let opens = matches!(one.what, What::Behind { .. }) || kind == Kind::Notes;
        Self {
            key: Key::UnderWay(one.id),
            kind,
            name: one.name.clone(),
            far,
            ends: match kind {
                Kind::Written => None,
                Kind::Behind | Kind::Notes | Kind::Lesson if one.stands != Stands::Failed => {
                    Some((one.id, Ends::Stop))
                }
                _ => Some((one.id, Ends::Forget)),
            },
            press: match kind {
                _ if opens => Some(Press::Opens(one.id)),
                Kind::Done => Some(Press::ShowsMe(one.id)),
                _ => None,
            },
            open: opened == Some(one.id),
        }
    }

    fn before(entry: &Entry, clock: SystemTime, language: Language) -> Self {
        Self {
            key: Key::Before(entry.id.clone()),
            kind: match entry.of {
                Of::Meeting => Kind::Meeting,
                Of::Conversation => Kind::Conversation,
            },
            name: titled(entry, language),
            far: day(entry.last, clock, language),
            ends: None,
            press: Some(Press::Window(entry.id.clone())),
            open: false,
        }
    }

    /// The words of it, for who doesn't see it.
    fn read(&self) -> String {
        [self.name.as_str(), &self.far].into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join(", ")
    }
}

/// What the card holds now, `opened` being the one of what is under way that
/// is looked at.
pub fn parts(shown: &Shown, opened: Option<u64>, clock: SystemTime, language: Language) -> Vec<Part> {
    let mut all: Vec<&UnderWay> = shown.under_way.iter().collect();
    // The last are for the window, but never what others are written down by.
    while all.len() > MOST
        && let Some(at) = all.iter().rposition(|one| !hears(one))
    {
        all.remove(at);
    }
    let opened = all.iter().find(|one| {
        opened == Some(one.id) && (matches!(one.what, What::Behind { .. }) || hears(one))
    });
    let mut parts = vec![Part::Field { jots: opened.is_some_and(|one| hears(one)) }];
    if !all.is_empty() {
        parts.push(Part::Title(Title::UnderWay));
    }
    for one in &all {
        parts.push(Part::Line(Line::under_way(one, opened.map(|one| one.id), clock, language)));
        if opened.is_none_or(|opened| opened.id != one.id) {
            continue;
        }
        let What::Notes { since } = one.what else {
            let peek = shown.peek.clone().filter(|peek| peek.id == one.id);
            parts.push(Part::Works { id: one.id, now: one.now.clone(), peek });
            continue;
        };
        let trouble = (!one.now.is_empty()).then(|| Part::Trouble(one.now.clone()));
        let Some(notes) = &shown.notes else {
            parts.extend(trouble);
            continue;
        };
        let said = &notes.said[notes.said.len().saturating_sub(SAID)..];
        let named = named(said, language);
        parts.extend(said.iter().map(|said| Part::Said {
            at: said.at,
            long: when::counted(since, said.at),
            by: said.by.clone(),
            named,
            text: said.text.clone(),
        }));
        parts.extend(trouble);
        if !notes.wrote.is_empty() {
            parts.push(Part::Wrote(notes.wrote.join(" · ")));
        }
    }
    // What is looked at has the room.
    if opened.is_none() && !shown.earlier.is_empty() {
        parts.push(Part::Title(Title::Earlier));
        parts.extend(
            shown.earlier.iter().take(LAST).map(|entry| Part::Line(Line::before(entry, clock, language))),
        );
    }
    parts.push(Part::Foot { hides: !takes_notes(shown) });
    parts
}

/// The room that the longest name among those of `said` takes.
fn named(said: &[Said], language: Language) -> f32 {
    let longest = said.iter().map(|said| said.by.shown(language).chars().count()).max().unwrap_or(0);
    (longest as f32 * 8.).clamp(NAMED.0, NAMED.1)
}

/// The same with what is asked, when something is while the user writes: it
/// comes over what they write, which has the room with it.
pub fn asked_over(mut parts: Vec<Part>, asked: Option<Approval>) -> Vec<Part> {
    if let Some(asked) = asked {
        parts.retain(|part| matches!(part, Part::Field { .. } | Part::Foot { .. }));
        parts.insert(0, Part::Asks(asked));
    }
    parts
}

impl Pill {
    /// One of the parts, as high as it wants to be. `high` is the room it has
    /// meanwhile.
    pub(super) fn part(
        &self,
        part: &Part,
        high: f32,
        live: bool,
        pops: &Pops,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let inside = match part {
            Part::Asks(asked) => {
                // It was there without the field, or comes with its room.
                return div()
                    .w(px(bar::ONE))
                    .child(self.question(asked, &pops.there(live), cx))
                    .child(div().h(px(1.)).mx(px(4.)).bg(cx.theme().colors().line_soft))
                    .into_any_element();
            }
            Part::Field { jots } => self.field(*jots, high, live, window, cx),
            Part::Title(title) => self.section(*title, live, cx),
            Part::Line(line) => self.line(line, live, window, cx),
            Part::Works { id, now, peek } => self.works(*id, now, peek.as_ref(), live, cx),
            Part::Said { long, by, named, text, .. } => self.said(long, by, *named, text, cx),
            Part::Trouble(why) => div()
                .px(px(16.))
                .pb(px(10.))
                .text_color(cx.theme().colors().ink_2)
                .child(why.clone())
                .into_any_element(),
            Part::Wrote(wrote) => self.wrote(wrote, cx),
            Part::Foot { hides } => self.foot(*hides, live, cx),
        };
        let inside = div()
            .w(px(bar::ONE))
            .text_size(px(tokens::TEXT_SM))
            .line_height(px(19.5))
            .child(inside);
        pops.part(part.comes(), inside)
    }

    /// The field to write in. What sends stays at its foot, as that makes
    /// room for one more line.
    fn field(&self, jots: bool, high: f32, live: bool, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let home = self.home.read(cx);
        let language = home.language();
        let empty = self.composer.read(cx).text().trim().is_empty();
        // What goes on is stopped from where one would send something else.
        let stops = empty && self.busy(cx);
        let send = if stops {
            Self::stop("send", None, theme)
                .tooltip(language.pick("Stop", "Arrêter"), None::<String>)
                .on_click(cx.listener(move |pill, _, _, cx| {
                    if live {
                        pill.home.read(cx).tell(Command::Stop);
                    }
                }))
        } else {
            let button = Self::button("send", IconName::ArrowUp);
            if empty { legible::quiet(button, theme) } else { button.variant(ButtonVariant::Primary) }
                .tooltip(language.pick("Send", "Envoyer"), Some(words::enter(language)))
                .on_click(cx.listener(move |pill, _, _, cx| {
                    if live {
                        pill.send(cx);
                    }
                }))
        };
        let asks = if jots {
            language.pick("Ask, or jot something down", "Demandez, ou notez quelque chose")
        } else {
            language.pick("What do you want done?", "Que voulez-vous faire ?")
        };
        self.composer.update(cx, |composer, cx| composer.set_placeholder(words::hint(asks), cx));
        let focus = self.composer.focus_handle(cx);
        if live && self.lost(window, cx) {
            window.focus(&focus, cx);
        }
        div()
            .relative()
            .min_h(px(bar::HIGH))
            .pl(px(bar::TO_WORDS))
            .pr(px(40.))
            .py(px(4.))
            .line_height(px(18.))
            .child(Self::keeps(div().py(px(5.)).child(self.composer.clone()), None, cx))
            .child(
                div()
                    .absolute()
                    .right(px(4.))
                    .top(px(high.max(bar::HIGH) - 32.))
                    .occlude()
                    .child(send),
            )
            .into_any_element()
    }

    /// Whether nothing in the card has the keys: the field takes them.
    fn lost(&self, window: &Window, cx: &gpui::App) -> bool {
        self.keys.is_focused(window) || !self.keys.contains_focused(window, cx)
    }

    /// The line over a section, and its name. Those of before lead to the
    /// rest of them.
    fn section(&self, title: Title, live: bool, cx: &Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let colors = theme.colors();
        let language = self.home.read(cx).language();
        let name = match title {
            Title::UnderWay => language.pick("Under way", "En cours"),
            Title::Earlier => language.pick("Earlier", "Plus tôt"),
        };
        let all = (title == Title::Earlier).then(|| {
            legible::quiet(Button::new("see-all"), theme)
                .label(language.pick("See all", "Tout voir"))
                .leads_on()
                .variant(ButtonVariant::Ghost)
                .size(ButtonSize::Xs)
                .on_click(cx.listener(move |pill, _, _, cx| {
                    if live {
                        pill.opens_window(Page::All, cx);
                    }
                }))
        });
        div()
            .px(px(4.))
            // The field has its own room under it.
            .when(title == Title::Earlier, |all| all.pt(px(4.)))
            .child(
                div()
                    .border_t_1()
                    .border_color(colors.line_soft)
                    .px(px(10.))
                    .pt(px(8.))
                    .pb(px(2.))
                    .text_size(px(tokens::TEXT_XS))
                    .text_color(colors.ink_3)
                    .flex()
                    .items_center()
                    .child(div().flex_1().child(name))
                    // It ends where the lines do, and takes no more height
                    // than the name.
                    .children(all.map(|all| div().occlude().my(px(-4.)).mr(px(-4.)).child(all))),
            )
            .into_any_element()
    }

    fn line(&self, line: &Line, live: bool, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let colors = theme.colors();
        let language = self.home.read(cx).language();
        let named = |part: &'static str| -> ElementId {
            match &line.key {
                Key::UnderWay(id) => (part, *id).into(),
                key => SharedString::from(format!("{part} {key:?}")).into(),
            }
        };
        let icon = match line.kind {
            Kind::Behind => Some(IconName::AppWindow),
            Kind::Watch => Some(IconName::Eye),
            Kind::Reminder => Some(IconName::Clock),
            Kind::Lesson => Some(IconName::ListChecks),
            Kind::Notes => None,
            Kind::Written | Kind::Meeting => Some(IconName::NotePencil),
            Kind::Done => Some(IconName::Check),
            Kind::Conversation => Some(IconName::ChatCircle),
        };
        let icon = match icon {
            Some(icon) => Icon::new(icon).size(px(15.)).color(colors.ink_2).into_any_element(),
            None => div().size(px(8.)).rounded_full().bg(colors.red).into_any_element(),
        };
        let ends = line.ends.map(|(one, ends)| {
            let (button, name) = match ends {
                Ends::Stop => (Self::stop(named("ends"), None, theme), language.pick("Stop", "Arrêter")),
                Ends::Forget => (
                    legible::quiet(Self::button(named("ends"), IconName::X), theme),
                    if line.kind == Kind::Done {
                        language.pick("Close", "Fermer")
                    } else {
                        language.pick("Forget", "Oublier")
                    },
                ),
            };
            let button = button.tooltip(name, None::<String>).on_click(cx.listener(move |pill, _, _, cx| {
                if live {
                    pill.home.read(cx).tell(Command::End(one));
                }
            }));
            div().flex_none().w(px(AT_END)).mr(px(2.)).child(button)
        });
        let id = named("line");
        let mut inside = div()
            .id(id.clone())
            .flex()
            .flex_1()
            .min_w_0()
            .h_full()
            .items_center()
            .gap(px(8.))
            .pl(px(10.))
            .pr(px(if line.ends.is_some() { 8. } else { 10. }))
            .role(if line.press.is_some() { Role::Button } else { Role::Label })
            .aria_label(line.read())
            .child(div().flex().flex_none().w(px(16.)).justify_center().child(icon))
            .child(div().flex_1().min_w_0().truncate().child(line.name.clone()))
            .child(
                div()
                    .flex_none()
                    .text_size(px(tokens::TEXT_XS))
                    .font_features(tabular_figures())
                    .text_color(colors.ink_3)
                    .child(line.far.clone()),
            );
        if matches!(line.press, Some(Press::Opens(_))) {
            inside = inside.aria_expanded(line.open);
        }
        if let Some(press) = line.press.clone().filter(|_| live) {
            let press_it = cx.listener(move |pill: &mut Self, _: &ClickEvent, _, cx| pill.presses(&press, cx));
            inside = focus::pressable(inside, &id, tokens::RADIUS_CONTROL, window, cx).on_click(press_it);
        }
        div()
            .px(px(4.))
            .child(
                div()
                    .id(named("row"))
                    // Which one is stopped is heard there too.
                    .role(Role::Group)
                    .aria_label(line.name.clone())
                    .flex()
                    .items_center()
                    .h(px(HIGH))
                    .rounded(px(tokens::RADIUS_CONTROL))
                    // Apart from the bar, as all that is pressed in the card.
                    .occlude()
                    .when(line.press.is_some(), |row| row.hover(|row| row.bg(colors.hover)))
                    .child(inside)
                    .children(ends),
            )
            .into_any_element()
    }

    /// Goes with what a line does.
    fn presses(&mut self, press: &Press, cx: &mut Context<Self>) {
        match press {
            Press::Opens(id) => {
                let opened = (self.opened != Some(*id)).then_some(*id);
                self.opens(opened, cx);
            }
            Press::ShowsMe(id) => self.shows_me(*id, cx),
            Press::Window(id) => self.opens_window(Page::Entry(id.into()), cx),
        }
    }

    /// Brings the window it is about to the front: the card has done its part.
    pub(super) fn shows_me(&mut self, id: u64, cx: &mut Context<Self>) {
        self.home.read(cx).tell(Command::ShowMe(id));
        self.write(false, cx);
    }

    /// What work behind sees of its window, and what it is at.
    fn works(&self, id: u64, now: &str, peek: Option<&Peek>, live: bool, cx: &mut Context<Self>) -> AnyElement {
        let colors = cx.theme().colors();
        let language = self.home.read(cx).language();
        let high = peek.map_or(94., |peek| tall(peek, PICTURE));
        div()
            .flex()
            .gap(px(tokens::SPACE_3))
            .pl(px(UNDER))
            .pr(px(INSET))
            .pb(px(8.))
            .child(self.picture(peek, PICTURE.0, high, cx))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .justify_between()
                    .items_start()
                    .child(div().text_color(colors.ink_2).line_clamp(3).child(now.to_string()))
                    .child(
                        div().ml(px(-10.)).occlude().child(
                            Button::new("show-me")
                                .label(words::show_me(language))
                                .variant(ButtonVariant::Ghost)
                                .size(ButtonSize::Sm)
                                .on_click(cx.listener(move |pill, _, _, cx| {
                                    if live {
                                        pill.shows_me(id, cx);
                                    }
                                })),
                        ),
                    ),
            )
            .into_any_element()
    }

    /// A picture of a window, or its room until it comes.
    pub(super) fn picture(&self, peek: Option<&Peek>, wide: f32, high: f32, cx: &Context<Self>) -> AnyElement {
        let colors = cx.theme().colors();
        let picture = peek.and_then(|peek| self.peeked.as_ref().filter(|(of, _)| of == peek));
        let round = px(tokens::RADIUS_CONTROL);
        div()
            .relative()
            .flex_none()
            .w(px(wide))
            .h(px(high))
            .rounded(round)
            .bg(colors.inset)
            .children(picture.map(|(_, picture)| {
                img(picture.clone()).size_full().rounded(round).object_fit(gpui::ObjectFit::Fill)
            }))
            .child(div().absolute().inset_0().rounded(round).border_1().border_color(colors.line))
            .into_any_element()
    }

    /// Something that was said: when, by whom, and what.
    fn said(&self, long: &str, by: &By, named: f32, text: &str, cx: &Context<Self>) -> AnyElement {
        let colors = cx.theme().colors();
        let language = self.home.read(cx).language();
        // Nobody said yet that it is them: it is fainter.
        let (color, weight) = match by {
            By::You => (colors.accent_ink, FontWeight::MEDIUM),
            By::Maybe(_) => (colors.ink_3, FontWeight::NORMAL),
            _ => (colors.ink_2, FontWeight::MEDIUM),
        };
        div()
            .flex()
            .pl(px(16.))
            .pr(px(INSET))
            .pb(px(10.))
            .child(
                div()
                    .flex_none()
                    .w(px(38.))
                    .text_size(px(tokens::TEXT_XS))
                    .font_features(tabular_figures())
                    .text_color(colors.ink_3)
                    .child(long.to_string()),
            )
            .child(
                div()
                    .flex_none()
                    .w(px(named))
                    .pr(px(tokens::SPACE_1))
                    .truncate()
                    .font_weight(weight)
                    .text_color(color)
                    .child(by.shown(language)),
            )
            .child(div().flex_1().min_w_0().line_clamp(3).child(text.to_string()))
            .into_any_element()
    }

    /// What the user jotted down.
    fn wrote(&self, wrote: &str, cx: &Context<Self>) -> AnyElement {
        let colors = cx.theme().colors();
        let language = self.home.read(cx).language();
        div()
            .pl(px(16.))
            .pr(px(INSET))
            .child(
                div()
                    .flex()
                    .gap(px(tokens::SPACE_2))
                    .border_t_1()
                    .border_color(colors.line_soft)
                    .py(px(8.))
                    .child(
                        div()
                            .flex_none()
                            .text_color(colors.ink_3)
                            .child(language.pick("You wrote", "Vos notes")),
                    )
                    .child(div().flex_1().min_w_0().line_clamp(3).child(wrote.to_string())),
            )
            .into_any_element()
    }

    /// The microphone, how it answers, the way out of sight, and the way to
    /// the settings.
    fn foot(&self, hides: bool, live: bool, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let colors = theme.colors();
        let home = self.home.read(cx);
        let language = home.language();
        let (muted, writes) = (home.shown.muted, home.is_set_to_write());
        let key = home.one_key();
        // While notes are taken the user is heard, even when it isn't for it:
        // in a call, it isn't unless they want it to be.
        let notes = takes_notes(&home.shown);
        let usual = notes && home.shown.in_call;
        let icon = if muted && !notes { IconName::MicrophoneSlash } else { IconName::Microphone };
        let microphone = legible::quiet(Self::button("microphone", icon), theme)
            .open(muted != usual)
            .tooltip(
                match (notes, muted) {
                    (true, true) => language.pick("Talk to it too", "Lui parler aussi"),
                    (true, false) => language.pick("Only take notes", "Seulement prendre des notes"),
                    (false, true) => language.pick("Turn the microphone on", "Activer le micro"),
                    (false, false) => language.pick("Turn the microphone off", "Couper le micro"),
                },
                key,
            )
            .on_click(cx.listener(move |pill, _, _, cx| {
                if live {
                    pill.home.update(cx, |home, _| home.toggle_microphone());
                }
            }));
        let answers = legible::quiet(Self::button("answers", IconName::TextAa), theme)
            .open(writes)
            .tooltip(
                if writes {
                    language.pick("Answer aloud", "Répondre à voix haute")
                } else {
                    language.pick("Answer in writing", "Répondre par écrit")
                },
                None::<String>,
            )
            .on_click(cx.listener(move |pill, _, _, cx| {
                if live {
                    pill.home.update(cx, |home, cx| {
                        home.ball.borrow_mut().orb.is_pushed();
                        home.writes(!writes, cx);
                    });
                }
            }));
        let hide = legible::quiet(Self::button("hide", IconName::EyeSlash), theme)
            .tooltip(language.pick("Hide", "Masquer"), key)
            .on_click(cx.listener(move |pill, _, _, cx| {
                if live {
                    // What brings it back is told as it goes.
                    pill.write(false, cx);
                    pill.home.update(cx, |home, cx| home.hide(cx));
                }
            }));
        div()
            .pt(px(4.))
            .px(px(4.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(2.))
                    .border_t_1()
                    .border_color(colors.line_soft)
                    .p(px(4.))
                    .child(
                        div()
                            .flex()
                            .gap(px(2.))
                            .occlude()
                            .child(microphone)
                            .child(answers)
                            .when(hides, |foot| foot.child(hide)),
                    )
                    .child(div().flex_1())
                    .child(
                        div().occlude().child(
                            legible::quiet(Self::button("settings", IconName::GearSix), theme)
                                .tooltip(language.pick("Settings", "Réglages"), None::<String>)
                                .on_click(cx.listener(move |pill, _, _, cx| {
                                    if live {
                                        pill.opens_window(Page::Settings, cx);
                                    }
                                })),
                        ),
                    ),
            )
            .into_any_element()
    }
}

/// How high a picture is in a place so wide, and at most so high.
pub fn tall(peek: &Peek, (wide, most): (f32, f32)) -> f32 {
    (wide * peek.high.max(1) as f32 / peek.wide.max(1) as f32).min(most)
}

#[cfg(test)]
mod tests {
    use super::*;
    use conversation::under_way::{Notes, Said};
    use jiff::{civil::date, tz::TimeZone};
    use std::time::Duration;

    fn one(id: u64, what: What) -> UnderWay {
        let works = matches!(what, What::Behind { .. });
        let now = if works { "At it".into() } else { String::new() };
        UnderWay { id, what, name: format!("Name {id}"), now, far: works.then_some((4, 6)), stands: Stands::Goes }
    }

    fn behind(id: u64) -> UnderWay {
        one(id, What::Behind { window: "Registration".into() })
    }

    fn entry(id: &str) -> Entry {
        let began = SystemTime::UNIX_EPOCH;
        Entry { id: id.into(), of: Of::Meeting, title: id.into(), began, last: began }
    }

    fn keys(shown: &Shown, opened: Option<u64>) -> Vec<Key> {
        parts(shown, opened, SystemTime::UNIX_EPOCH, Language::English).iter().map(Part::key).collect()
    }

    fn lines(shown: &Shown) -> Vec<Line> {
        parts(shown, None, SystemTime::UNIX_EPOCH, Language::English)
            .into_iter()
            .filter_map(|part| match part {
                Part::Line(line) => Some(line),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn what_it_tells_another_day_says_which() {
        let at = |day: i8, hour: i8| -> SystemTime {
            let at = date(2026, 6, day).at(hour, 5, 0, 0);
            at.to_zoned(TimeZone::system()).expect("an hour there is").into()
        };
        for (when, english, french) in [
            (at(10, 15), "15:05", "15:05"),
            (at(11, 9), "Tomorrow 09:05", "Demain 09:05"),
            (at(20, 9), "20 Jun 09:05", "20 juin 09:05"),
        ] {
            assert_eq!(rings(when, at(10, 11), Language::English), english);
            assert_eq!(rings(when, at(10, 11), Language::French), french);
        }
    }

    #[test]
    fn the_card_is_always_the_same_with_what_there_is() {
        let mut shown = Shown::default();
        assert_eq!(keys(&shown, None), [Key::Field, Key::Foot]);
        shown.earlier = ["a", "b", "c"].map(entry).to_vec();
        let before = |id: &str| Key::Before(id.into());
        let earlier = [Key::Title(Title::Earlier), before("a"), before("b"), Key::Foot];
        assert_eq!(keys(&shown, None)[1..], earlier);
        shown.under_way = vec![behind(1), one(2, What::Watch)];
        let under_way = [Key::Field, Key::Title(Title::UnderWay), Key::UnderWay(1), Key::UnderWay(2)];
        assert_eq!(keys(&shown, None), [under_way.as_slice(), &earlier].concat());
        // The one that is looked at has the room, right under its line.
        let open = [Key::Field, Key::Title(Title::UnderWay), Key::UnderWay(1), Key::Works(1), Key::UnderWay(2), Key::Foot];
        assert_eq!(keys(&shown, Some(1)), open);
        // There is nothing to look at of what is waited for.
        assert_eq!(keys(&shown, Some(2)), keys(&shown, None));
        assert_eq!(keys(&shown, Some(9)), keys(&shown, None));
    }

    #[test]
    fn what_is_asked_comes_over_what_the_user_writes() {
        let mut shown = Shown { under_way: vec![behind(1)], earlier: vec![entry("a")], ..Shown::default() };
        let input = serde_json::json!({ "question": "Send it?" });
        let ask = agents::Ask { tool: String::new(), input, kind: String::new(), name: String::new() };
        shown.view.asked = Some((ask, false));
        let asked = Approval::of(&shown, &conversation::Settings::default());
        let parts = || parts(&shown, None, SystemTime::UNIX_EPOCH, Language::English);
        let keys = |parts: Vec<Part>| parts.iter().map(Part::key).collect::<Vec<_>>();
        assert_eq!(keys(asked_over(parts(), asked)), [Key::Asks, Key::Field, Key::Foot]);
        assert_eq!(asked_over(parts(), None), parts());
    }

    #[test]
    fn each_line_says_how_far_it_is_and_what_ends_it() {
        let mut shown = Shown::default();
        let mut done = behind(3);
        done.stands = Stands::Done;
        let mut paused = behind(4);
        paused.stands = Stands::GivesWay;
        let notes = one(5, What::Notes { since: SystemTime::UNIX_EPOCH });
        shown.under_way = vec![behind(1), one(2, What::Watch), done, paused, notes];
        let lines = lines(&shown);
        let far: Vec<&str> = lines.iter().map(|line| line.far.as_str()).collect();
        assert_eq!(far, ["4 of 6", "", "", "Paused", "0:00"]);
        let ends: Vec<_> = lines.iter().map(|line| line.ends.expect("a way to end it")).collect();
        let (stop, forget) = (Ends::Stop, Ends::Forget);
        assert_eq!(ends, [(1, stop), (2, forget), (3, forget), (4, stop), (5, stop)]);
        assert_eq!(lines[0].read(), "Name 1, 4 of 6");
        assert_eq!(lines[1].press, None);
    }

    #[test]
    fn a_picture_keeps_its_shape_until_it_is_too_high() {
        let peek = |wide, high| Peek { id: 1, wide, high, pixels: Vec::new().into() };
        assert_eq!(tall(&peek(600, 400), (150., 112.)), 100.);
        assert_eq!(tall(&peek(600, 900), (150., 112.)), 112.);
        assert_eq!(tall(&peek(0, 0), (150., 112.)), 112.);
    }

    #[test]
    fn the_notes_have_their_line_however_much_goes_on() {
        let mut shown = Shown { under_way: (0..9).map(behind).collect(), ..Shown::default() };
        shown.under_way.push(one(9, What::Notes { since: SystemTime::UNIX_EPOCH }));
        let ids: Vec<Key> = lines(&shown).into_iter().map(|line| line.key).collect();
        assert_eq!((ids.len(), ids.last()), (MOST, Some(&Key::UnderWay(9))));
        // And they are what is open first.
        assert_eq!(opens_on(&shown), Some(9));
        shown.under_way.pop();
        assert_eq!(opens_on(&shown), None);
        shown.under_way.truncate(1);
        assert_eq!(opens_on(&shown), Some(0));
    }

    #[test]
    fn what_is_said_goes_by_with_what_the_user_wrote_under_it() {
        let since = SystemTime::UNIX_EPOCH;
        let who = |at: u64| if at.is_multiple_of(2) { By::You } else { By::Voice(3) };
        let said = |at: u64| Said { at: since + Duration::from_secs(at), by: who(at), text: "Yes.".into() };
        let mut shown = Shown { under_way: vec![one(1, What::Notes { since })], ..Shown::default() };
        assert_eq!(keys(&shown, Some(1)).len(), 4);
        shown.notes = Some(Notes {
            said: (718..724).map(said).collect(),
            wrote: vec!["chairs: rent!".into(), "ask Tom".into()],
            ..Notes::default()
        });
        let parts = parts(&shown, Some(1), since, Language::English);
        assert_eq!(parts[0], Part::Field { jots: true });
        let long: Vec<&str> = parts
            .iter()
            .filter_map(|part| match part {
                Part::Said { long, .. } => Some(long.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(long, ["12:00", "12:01", "12:02", "12:03"]);
        // A name that comes is of the same lines, and a long one has its room.
        let before = keys(&shown, Some(1));
        let room = |shown: &Shown| {
            let parts = super::parts(shown, Some(1), since, Language::English);
            parts.iter().find_map(|part| match part {
                Part::Said { named, .. } => Some(*named),
                _ => None,
            })
        };
        assert_eq!(room(&shown), Some(NAMED.0));
        for said in shown.notes.iter_mut().flat_map(|notes| &mut notes.said).filter(|said| said.by != By::You) {
            said.by = By::Maybe("Alexandre".into());
        }
        assert_eq!(keys(&shown, Some(1)), before);
        assert!(room(&shown) > Some(NAMED.0));
        assert!(parts.contains(&Part::Wrote("chairs: rent! · ask Tom".into())));
        // And why nothing more comes, when something is in the way.
        assert!(!keys(&shown, Some(1)).contains(&Key::Trouble));
        shown.under_way[0].now = "I hear the call, but no words.".into();
        assert!(keys(&shown, Some(1)).contains(&Key::Trouble));
        // It can't be put out of sight while others are written down.
        assert_eq!(parts.last(), Some(&Part::Foot { hides: false }));
        // Once nothing is heard any more, there is nothing to look at.
        shown.under_way[0].stands = Stands::Ends;
        assert_eq!(keys(&shown, Some(1)).len(), 4);
        assert_eq!(lines(&shown)[0].ends, None);
    }
}
