//! The voices it knows, behind the row that says when it listens: the user's
//! own, those of the others, and what it does of everyone else.

use super::{Preferences, SettingRow, rows_of, small};
use conversation::{
    Command, Settings,
    engine::{Knows, Other},
    people::May,
    settings::Others,
    voice::How,
};
use fndn::{ActiveTheme as _, Button, ButtonSize, ButtonVariant, Card, IconName, Select, tokens};
use gpui::{
    AnyElement, Context, FontWeight, InteractiveElement as _, IntoElement as _, KeyDownEvent, ParentElement as _,
    Role, StatefulInteractiveElement as _, Styled as _, Window, div, px,
};
use jiff::{Timestamp, civil::Date, tz::TimeZone};
use speech::Language;
use std::time::SystemTime;

/// Whether the user is listened to, and only those they let in.
pub fn is_alone(knows: &Knows, settings: &Settings) -> bool {
    knows.how.is_some() && settings.others != Others::Heard
}

/// Someone who was let in without a name.
pub fn someone(other: &Other, l: Language) -> String {
    other.name.clone().unwrap_or_else(|| l.pick("Guest", "Invité").into())
}

/// The day of `at`, as it is said on `today`.
fn day(at: SystemTime, today: Date, l: Language) -> String {
    let Ok(at) = Timestamp::try_from(at) else { return String::new() };
    let day = at.to_zoned(TimeZone::system()).date();
    if day == today {
        return l.pick("today", "aujourd'hui").into();
    }
    const MONTHS: [(&str, &str); 12] = [
        ("January", "janvier"), ("February", "février"), ("March", "mars"), ("April", "avril"), ("May", "mai"),
        ("June", "juin"), ("July", "juillet"), ("August", "août"), ("September", "septembre"),
        ("October", "octobre"), ("November", "novembre"), ("December", "décembre"),
    ];
    let (english, french) = MONTHS[usize::from(day.month().unsigned_abs()) - 1];
    let first = if day.day() == 1 && l == Language::French { "er" } else { "" };
    let year = if day.year() == today.year() { String::new() } else { format!(" {}", day.year()) };
    format!("{}{first} {}{year}", day.day(), l.pick(english, french))
}

/// What is known of someone else, and what it does of what they say.
fn theirs(other: &Other, today: Date, l: Language) -> String {
    let since = day(other.since, today, l);
    let on = if since == day(SystemTime::now(), today, l) { "" } else { l.pick("on ", "le ") };
    let who = someone(other, l);
    let of = l.pick("", if who.starts_with(['A', 'E', 'I', 'O', 'U', 'Y', 'É', 'È', 'H']) { "d'" } else { "de " });
    match other.may {
        _ if other.name.is_none() => l.pick(
            "Without a name, forgotten within the day. Can say \u{201c}I'm Lina\u{201d}.".into(),
            "Sans nom, oublié dans la journée. Peut dire « Je suis Lina ».".into(),
        ),
        May::BeNamed => l.pick(
            format!("Named {on}{since}. Gives a name in the notes, nothing more."),
            format!("Voix nommée {on}{since}. Donne un nom dans les notes, rien de plus."),
        ),
        May::Ask => l.pick(
            format!("Known since {since}. What {who} asks for of yours waits for your yes."),
            format!("Voix connue depuis {on}{since}. Ce que {who} demande de vos affaires attend votre oui."),
        ),
        May::AskAsUser => l.pick(
            format!("Known since {since}. Can ask for anything of yours, as you can."),
            format!("Voix connue depuis {on}{since}. Les demandes {of}{who} valent les vôtres."),
        ),
    }
}

/// How it knows the user's voice.
fn yours(knows: &Knows, l: Language) -> &'static str {
    match knows.how {
        Some(How::Reading) => l.pick("Learnt from what you read aloud.", "Apprise de ce que vous avez lu à voix haute."),
        Some(How::Talking) => l.pick("Learnt from what you say to it.", "Apprise de ce que vous lui dites."),
        None if knows.learns => l.pick(
            "It is learning it from what you say to it. Until then, it listens to everyone.",
            "Aloud l'apprend de ce que vous lui dites. D'ici là, il écoute tout le monde.",
        ),
        None => l.pick("Not learnt. It listens to everyone.", "Pas encore apprise. Aloud écoute tout le monde."),
    }
}

/// What it does of what the others say.
fn others(knows: &Knows, settings: &Settings, l: Language) -> &'static str {
    if is_alone(knows, settings) && settings.others == Others::Ask {
        l.pick("Left alone, unless they call it by its name.", "Laissés de côté, sauf s'ils l'appellent par son nom.")
    } else if is_alone(knows, settings) {
        l.pick("Left alone. The key works for anyone who holds it.", "Laissés de côté. La touche marche pour qui la tient.")
    } else if settings.others != Others::Heard {
        l.pick("Listened to until it knows your voice.", "Écoutés tant qu'Aloud ne connaît pas votre voix.")
    } else {
        l.pick("Listened to, as you are.", "Écoutés, comme vous.")
    }
}

/// How wide what someone may do is.
const MAY: (f32, f32) = (158., 178.);

impl Preferences {
    /// Goes to the voices, or back to the rest.
    pub(crate) fn goes_to_voices(&mut self, goes: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.at_voices = goes;
        window.focus(&self.page, cx);
        cx.notify();
    }

    /// The button that opens them, and what the row says meanwhile.
    pub(super) fn voices_button(l: Language, cx: &mut Context<Self>) -> Button {
        small("voices", l.pick("Voices", "Voix"))
            .on_click(cx.listener(|this, _, window, cx| this.goes_to_voices(true, window, cx)))
    }

    pub(super) fn voices(&self, cx: &mut Context<Self>) -> AnyElement {
        let home = self.home.read(cx);
        let l = home.language();
        let (settings, knows, by_hand) = (home.settings.clone(), home.shown.knows.clone(), home.shown.by_hand);
        let colors = cx.theme().colors();
        let tells = |command: fn() -> Command| {
            let home = self.home.clone();
            move |_: &gpui::ClickEvent, _: &mut Window, cx: &mut gpui::App| {
                home.update(cx, |home, cx| {
                    // What is read is in the pill.
                    home.show(cx);
                    home.tell(command());
                });
            }
        };
        let known = knows.how.is_some();
        let some = known || knows.learns;
        let learn = if known { l.pick("Learn again", "Réapprendre") } else { l.pick("Learn", "Apprendre") };
        let learn = small("learn", learn)
            .variant(if some { ButtonVariant::Ghost } else { ButtonVariant::Secondary })
            // It takes a microphone.
            .disabled(by_hand || knows.reads.is_some())
            .on_click(tells(|| Command::LearnVoice));
        let forget = some.then(|| small("forget", l.pick("Forget", "Oublier")).on_click(tells(|| Command::ForgetVoice)));
        let choice = self.select(
            "others",
            [
                l.pick("Ask me", "Me demander").into(),
                l.pick("Leave alone", "Laisser de côté").into(),
                l.pick("Listen", "Écouter").into(),
            ],
            Others::ALL.iter().position(|others| *others == settings.others),
            cx,
            |settings, at| settings.others = Others::ALL[at],
        );
        let mut rows = vec![
            SettingRow::new(
                l.pick("You", "Vous"),
                yours(&knows, l),
                div().flex().items_center().gap(px(6.)).child(learn).children(forget),
            ),
        ];
        let today = jiff::Zoned::now().date();
        for other in &knows.people {
            let id = other.id;
            let (home, forgets) = (self.home.clone(), self.home.clone());
            let now = May::ALL.iter().position(|may| *may == other.may).unwrap_or_default();
            let may = [
                l.pick("In meetings", "En réunion"),
                l.pick("Listen, ask me first", "Écouter, me demander"),
                l.pick("Listen, as to me", "Écouter, comme moi"),
            ]
            .into_iter()
            .fold(Select::new(("may", id), now, px(l.pick(MAY.0, MAY.1))).small().subtle(), Select::option)
            .on_change(move |at, _, cx| home.update(cx, |home, _| home.tell(Command::May(id, May::ALL[at]))));
            let forget = Button::new(("forget", id))
                .label(l.pick("Forget", "Oublier"))
                .size(ButtonSize::Sm)
                .on_click(move |_, _, cx| forgets.update(cx, |home, _| home.tell(Command::ForgetSomeone(id))));
            rows.push(SettingRow::new(
                someone(other, l),
                theirs(other, today, l),
                div().flex().items_center().gap(px(6.)).child(may).child(forget),
            ));
        }
        rows.push(SettingRow::new(l.pick("Everyone else", "Les autres"), others(&knows, &settings, l), choice));
        let back = Button::new("back")
            .icon(IconName::ArrowLeft)
            .variant(ButtonVariant::Ghost)
            .size(ButtonSize::Sm)
            .tooltip(l.pick("Settings", "Réglages"), None::<gpui::SharedString>)
            .on_click(cx.listener(|this, _, window, cx| this.goes_to_voices(false, window, cx)));
        let title = l.pick("Voices it knows", "Les voix qu'Aloud connaît");
        let about = l.pick(
            "A print of a voice is a few hundred numbers, kept on this computer and sent nowhere. The sound isn't kept. It isn't a lock: a recording or a similar voice can pass.",
            "Une empreinte de voix, ce sont quelques centaines de nombres, gardés sur cet ordinateur et envoyés nulle part. Le son n'est pas gardé. Ce n'est pas un verrou\u{a0}: un enregistrement ou une voix proche peut passer.",
        );
        div()
            .id("voices-page")
            .role(Role::Group)
            .aria_label(title)
            .flex()
            .flex_col()
            .gap(px(tokens::SPACE_3))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" {
                    this.goes_to_voices(false, window, cx);
                    cx.stop_propagation();
                }
            }))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(tokens::SPACE_2))
                    .child(back)
                    .child(div().line_height(px(20.)).font_weight(FontWeight::SEMIBOLD).child(title)),
            )
            .child(rows_of(Card::new(), rows))
            .child(
                div()
                    .px(px(tokens::SPACE_2))
                    .text_size(px(tokens::TEXT_XS))
                    .line_height(px(17.))
                    .text_color(colors.ink_2)
                    .child(about),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn who_is_listened_to_is_said_as_it_is() {
        let mut settings = Settings::default();
        let mut knows = Knows::default();
        let said = |knows: &Knows, settings: &Settings| {
            (yours(knows, Language::English), others(knows, settings, Language::English), is_alone(knows, settings))
        };
        let (you, rest, alone) = said(&knows, &settings);
        assert!(you.starts_with("Not learnt") && rest.starts_with("Listened to until") && !alone);
        knows.learns = true;
        assert!(said(&knows, &settings).0.starts_with("It is learning"));
        knows = Knows { how: Some(How::Reading), ..Knows::default() };
        let (you, rest, alone) = said(&knows, &settings);
        assert!(you.contains("read aloud") && rest.ends_with("call it by its name.") && alone);
        settings.others = Others::Alone;
        assert!(said(&knows, &settings).1.contains("The key works") && is_alone(&knows, &settings));
        settings.others = Others::Heard;
        assert_eq!(said(&knows, &settings).1, "Listened to, as you are.");
    }

    #[test]
    fn what_is_known_of_someone_says_since_when_and_what_they_may_ask() {
        let now = SystemTime::now();
        let today = jiff::Zoned::now().date();
        let mut lina = Other { id: 1, name: Some("Lina".into()), may: May::Ask, since: now, heard: now };
        assert_eq!(theirs(&lina, today, Language::English), "Known since today. What Lina asks for of yours waits for your yes.");
        lina.may = May::BeNamed;
        lina.since = Timestamp::from_second(1_780_500_000).expect("a time").into();
        let named = theirs(&lina, jiff::civil::date(2026, 12, 25), Language::French);
        assert_eq!(named, "Voix nommée le 3 juin. Donne un nom dans les notes, rien de plus.");
        assert!(theirs(&lina, jiff::civil::date(2027, 1, 2), Language::English).starts_with("Named on 3 June 2026."));
        lina.name = None;
        assert!(theirs(&lina, today, Language::English).starts_with("Without a name"));
        assert_eq!(someone(&lina, Language::French), "Invité");
    }
}
