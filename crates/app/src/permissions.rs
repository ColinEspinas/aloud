//! The window of what the user has to allow, on the systems that ask them:
//! macOS, for the microphone, the screen, and acting in the other
//! applications.
//!
//! It comes before anything else: a microphone opened before it is allowed
//! stays silent. What is allowed counts at once, but for the screen, which
//! macOS only lets an application see from its next start: it is asked for
//! last, and macOS itself then offers to start the application again. Whoever
//! puts that off does it from here.

use crate::{native, preferences::row::SettingRow, words};
use fndn::{
    ActiveTheme as _, Button, ButtonSize, ButtonVariant, Card, IconName, ScrollArea, Tag, TagTone,
    tokens,
};
use gpui::{
    AnyElement, App, AppContext as _, Bounds, Context, FontWeight, InteractiveElement as _,
    IntoElement, ParentElement as _, Render, StatefulInteractiveElement as _, Styled as _,
    TitlebarOptions, Window, WindowBounds, WindowOptions, div, px, size,
};
use screen::access::{self, Need};
use speech::Language;
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, ExitCode},
    time::Duration,
};

const WIDTH: f32 = 560.;
const HEIGHT: f32 = 460.;
/// How often what is allowed is looked at: the user changes it in another
/// application.
const LOOK: Duration = Duration::from_millis(500);
/// Where what the user does without is kept.
const WITHOUT: &str = "without.txt";
/// Where each is among what is asked for.
const HEARS: usize = 0;
const ACTS: usize = 1;
const SEES_IT: usize = 2;
/// How a run of the application asks another whether the screen can be seen:
/// macOS doesn't change what it answers to one that runs.
pub const SEES: &str = "--sees";

/// Answers the run that asks it.
pub fn sees() -> ExitCode {
    if access::has(Need::Screen) { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}

/// Whether the screen will be seen from the next start.
fn will_see() -> bool {
    let answer = std::env::current_exe().and_then(|own| Command::new(own).arg(SEES).output());
    answer.is_ok_and(|answer| answer.status.success())
}

fn name(need: Need) -> &'static str {
    match need {
        Need::Microphone => "microphone",
        Need::Screen => "screen",
        Need::Acting => "acting",
    }
}

/// Whether the user is to be asked, with what is `missing` and what they
/// chose to do `without` before. Nothing is heard without the microphone.
fn asks(missing: &[Need], without: &str) -> bool {
    missing
        .iter()
        .any(|need| *need == Need::Microphone || !without.lines().any(|line| line == name(*need)))
}

/// What the user does `without`, less what they have allowed since: were it
/// taken back, by a new version or by them, they are to be asked again.
fn still_without(without: &str, missing: &[Need]) -> String {
    let still = |line: &&str| missing.iter().any(|need| name(*need) == *line);
    without.lines().filter(still).map(|line| format!("{line}\n")).collect()
}

/// Whether macOS runs a copy of it from a place of its own, as it does when
/// it is opened from its disk image or from the downloads: what is allowed
/// there is lost by the next start.
fn astray(program: &Path) -> bool {
    let program = program.to_string_lossy();
    program.contains("/AppTranslocation/") || program.starts_with("/Volumes/Aloud")
}

/// Whether the application has to wait for the user to allow something.
pub fn wait(folder: &Path) -> bool {
    let missing: Vec<Need> = Need::ALL.into_iter().filter(|need| !access::has(*need)).collect();
    let kept = fs::read_to_string(folder.join(WITHOUT)).unwrap_or_default();
    let without = still_without(&kept, &missing);
    if without != kept {
        let _ = fs::write(folder.join(WITHOUT), &without);
    }
    for need in &missing {
        log::warn!("permissions: the user has yet to allow {need:?}");
    }
    asks(&missing, &without)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Known {
    pub allowed: bool,
    /// The system was asked to ask the user, since this window is open.
    pub asked: bool,
    /// It is allowed, and counts from the next start.
    pub next: bool,
}

impl Known {
    fn done(self) -> bool {
        self.allowed || self.next
    }
}

/// What the application does once it needn't wait for the user.
pub type Begins = Box<dyn FnOnce(&mut App)>;

pub struct Permissions {
    folder: PathBuf,
    language: Language,
    known: [Known; 3],
    /// The application runs already: this was opened from its settings.
    running: bool,
    begins: Option<Begins>,
    /// The screen could be seen as this was opened.
    saw: bool,
    /// It isn't where it has to be for what is allowed to last.
    astray: bool,
    /// It was started from a terminal, which macOS asks about in its place.
    from_a_terminal: bool,
}

/// Opens the window: before the application `begins`, or from its settings.
pub fn open(folder: PathBuf, language: Language, begins: Option<Begins>, cx: &mut App) {
    let running = begins.is_none();
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
            None,
            size(px(WIDTH), px(HEIGHT)),
            cx,
        ))),
        titlebar: Some(TitlebarOptions {
            title: Some(words::NAME.into()),
            ..Default::default()
        }),
        window_min_size: Some(size(px(440.), px(420.))),
        ..Default::default()
    };
    let opening = cx.open_window(options, move |window, cx| {
        if !running {
            // Nothing else is open: with it goes the application.
            window.on_window_should_close(cx, |_, cx| {
                native::ends("the window of the permissions was closed", cx);
                true
            });
        }
        cx.new(|cx| Permissions::new(folder, language, begins, window, cx))
    });
    cx.spawn(async move |cx| match opening.await {
        Ok(_) => cx.update(|cx| cx.activate(true)),
        Err(error) => {
            log::error!("the window of the permissions couldn't be opened: {error:#}");
            if !running {
                cx.update(|cx| native::ends("the window of the permissions couldn't be opened", cx));
            }
        }
    })
    .detach();
}

impl Permissions {
    fn new(
        folder: PathBuf,
        language: Language,
        begins: Option<Begins>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.spawn_in(window, async move |this, cx| {
            loop {
                let Ok(ahead) = this.update_in(cx, Self::looks) else {
                    break;
                };
                if ahead && cx.background_executor().spawn(async { will_see() }).await {
                    let _ = this.update(cx, |this, cx| {
                        this.known[SEES_IT].next = true;
                        log::info!("permissions: {:?}, true from the next start", Need::Screen);
                        cx.notify();
                    });
                }
                cx.background_executor().timer(LOOK).await;
            }
        })
        .detach();
        let known = Need::ALL.map(|need| Known { allowed: access::has(need), ..Known::default() });
        let mut this = Self::still(folder, language, begins.is_none(), known);
        this.begins = begins;
        this
    }

    /// One that only shows what it is given.
    pub fn still(folder: PathBuf, language: Language, running: bool, known: [Known; 3]) -> Self {
        let own = std::env::current_exe().ok();
        Self {
            folder,
            language,
            known,
            running,
            begins: None,
            saw: known[SEES_IT].allowed,
            astray: own.as_deref().is_some_and(astray),
            from_a_terminal: access::ASKED && !own.as_deref().is_some_and(native::is_an_application),
        }
    }

    /// Sees what the user has allowed since, in another application. Whether
    /// it remains to be known if the screen will be seen from the next start.
    fn looks(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let before = self.known;
        for (known, need) in self.known.iter_mut().zip(Need::ALL) {
            let allowed = access::has(need);
            if known.allowed != allowed {
                known.allowed = allowed;
                log::info!("permissions: {need:?}, {allowed}");
            }
        }
        if self.known != before {
            cx.notify();
            // Nothing more is asked here, and nothing waits for a new start.
            if self.begins.is_some() && self.saw && self.known.iter().all(|known| known.allowed) {
                self.start(window, cx);
                return false;
            }
            // The user is in the settings of macOS: here is what comes next.
            if self.known.iter().zip(before).any(|(now, before)| now.allowed && !before.allowed) {
                cx.activate(true);
            }
        }
        let screen = self.known[SEES_IT];
        screen.asked && !screen.done()
    }

    fn ask(&mut self, at: usize, cx: &mut Context<Self>) {
        let need = Need::ALL[at];
        if self.known[at].asked || access::refused(need) {
            log::info!("permissions: {need:?}, the settings are opened");
            access::show(need);
        } else {
            log::info!("permissions: {need:?}, macOS is asked");
            access::ask(need);
        }
        self.known[at].asked = true;
        cx.notify();
    }

    /// Goes on with what is allowed now.
    fn start(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // What was asked for and isn't allowed is done without too: the user
        // had their say, and would come back here at each start.
        let without: String = self
            .known
            .iter()
            .zip(Need::ALL)
            .filter(|(known, _)| !known.done())
            .map(|(_, need)| format!("{}\n", name(need)))
            .collect();
        log::info!("permissions: done, without {:?}", without.lines().collect::<Vec<_>>());
        if let Err(error) = fs::write(self.folder.join(WITHOUT), without) {
            log::warn!("permissions: the choice couldn't be kept: {error}");
        }
        let screen = self.known[SEES_IT];
        let waits = !self.saw && (screen.asked || screen.done());
        match self.begins.take() {
            Some(begins) if !waits => {
                window.remove_window();
                cx.defer(begins);
            }
            _ => native::starts_again(cx),
        }
    }

    fn row(&self, at: usize, cx: &mut Context<Self>) -> SettingRow {
        let l = self.language;
        let need = Need::ALL[at];
        let Known { asked, next, .. } = self.known[at];
        let done = self.known[at].done();
        let (title, hint) = match need {
            Need::Microphone => (
                l.pick("Microphone", "Microphone"),
                l.pick(
                    "To hear you. Your words are understood on this Mac.",
                    "Pour vous entendre. Vos paroles sont comprises sur ce Mac.",
                ),
            ),
            Need::Screen => (
                l.pick("Screen recording", "Enregistrement de l'écran"),
                if self.from_a_terminal {
                    l.pick("To see what you are talking about.", "Pour voir ce dont vous parlez.")
                } else {
                    l.pick(
                        "To see what you are talking about. Once it is on, macOS offers to quit and reopen Aloud: accept, and it comes back ready.",
                        "Pour voir ce dont vous parlez. Une fois activé, macOS propose de quitter et de rouvrir Aloud : acceptez, il revient prêt.",
                    )
                },
            ),
            Need::Acting => (
                l.pick("Accessibility", "Accessibilité"),
                l.pick(
                    "To read the windows, click and type for you.",
                    "Pour lire les fenêtres, cliquer et écrire pour vous.",
                ),
            ),
        };
        let hint = if next {
            l.pick(
                "It is on. Aloud sees the screen once it has started again.",
                "C'est activé. Aloud verra l'écran une fois redémarré.",
            )
        } else if done || !asked {
            hint
        } else {
            match need {
                Need::Microphone => l.pick(
                    "Answer the question macOS asks.",
                    "Répondez à la question de macOS.",
                ),
                // Accepted, it would quit the terminal.
                Need::Screen if self.from_a_terminal => l.pick(
                    "Turn on the application you started Aloud from, such as Terminal: macOS lists that one. If it offers to quit it, choose Later.",
                    "Activez l'application d'où vous avez lancé Aloud, comme Terminal : c'est elle que macOS liste. S'il propose de la quitter, remettez à plus tard.",
                ),
                Need::Acting if self.from_a_terminal => l.pick(
                    "Turn on the application you started Aloud from, such as Terminal: macOS lists that one.",
                    "Activez l'application d'où vous avez lancé Aloud, comme Terminal : c'est elle que macOS liste.",
                ),
                Need::Screen => l.pick(
                    "Turn Aloud on in the list, then choose Quit & Reopen. If you chose Later, come back here and start Aloud.",
                    "Activez Aloud dans la liste, puis acceptez de le quitter et de le rouvrir. Si vous avez remis à plus tard, revenez ici et démarrez Aloud.",
                ),
                Need::Acting => l.pick(
                    "Turn Aloud on in the list of the settings, then come back here.",
                    "Activez Aloud dans la liste des réglages, puis revenez ici.",
                ),
            }
        };
        let control = if done {
            Tag::new(l.pick("Allowed", "Autorisé"))
                .tone(TagTone::Green)
                .icon(Some(IconName::Check))
                .into_any_element()
        } else {
            let opens = asked || access::refused(need);
            Button::new(("allow", at))
                .label(if opens {
                    l.pick("Open the settings", "Ouvrir les réglages")
                } else {
                    l.pick("Allow", "Autoriser")
                })
                .variant(if self.comes_next() == Some(at) {
                    ButtonVariant::Primary
                } else {
                    ButtonVariant::Outline
                })
                .size(ButtonSize::Md)
                .on_click(cx.listener(move |this, _, _, cx| this.ask(at, cx)))
                .into_any_element()
        };
        SettingRow::new(title, hint, control).divided(at + 1 < Need::ALL.len())
    }

    /// What the user has yet to allow, the first of it.
    fn comes_next(&self) -> Option<usize> {
        self.known.iter().position(|known| !known.done())
    }

    /// What it can't do yet, once it can start.
    fn lacks(&self) -> Option<&'static str> {
        let l = self.language;
        if self.astray {
            return Some(l.pick(
                "First quit Aloud, drag it to Applications, and open it from there: else macOS forgets what you allow.",
                "Quittez d'abord Aloud, glissez-le dans Applications et ouvrez-le de là : sinon macOS oublie ce que vous autorisez.",
            ));
        }
        let is = |at: usize| self.known[at].done() || self.known[at].asked;
        match (is(HEARS), is(SEES_IT), is(ACTS)) {
            (false, ..) => Some(l.pick(
                "Aloud can't start without the microphone.",
                "Aloud ne peut pas démarrer sans le microphone.",
            )),
            (_, false, false) => Some(l.pick(
                "Without the other two, Aloud talks with you but neither sees nor acts.",
                "Sans les deux autres, Aloud parle avec vous mais ne voit rien et n'agit pas.",
            )),
            (_, false, true) => Some(l.pick(
                "Without the screen, Aloud doesn't see what you talk about.",
                "Sans l'écran, Aloud ne voit pas ce dont vous parlez.",
            )),
            (_, true, false) => Some(l.pick(
                "Without accessibility, Aloud sees but can't act.",
                "Sans l'accessibilité, Aloud voit mais n'agit pas.",
            )),
            _ => None,
        }
    }

    fn foot(&self, cx: &mut Context<Self>) -> AnyElement {
        let l = self.language;
        let colors = cx.theme().colors();
        let hears = self.known[HEARS].allowed;
        let start = Button::new("start")
            .label(if self.running {
                l.pick("Start Aloud again", "Redémarrer Aloud")
            } else {
                l.pick("Start Aloud", "Démarrer Aloud")
            })
            // One thing stands out at a time: what is to be done now.
            .variant(if self.comes_next().is_none() {
                ButtonVariant::Primary
            } else {
                ButtonVariant::Outline
            })
            .size(ButtonSize::Md)
            .disabled(!hears || self.astray)
            .on_click(cx.listener(|this, _, window, cx| this.start(window, cx)));
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(tokens::SPACE_4))
            .child(
                div()
                    .flex_1()
                    .text_size(px(tokens::TEXT_SM))
                    .text_color(colors.ink_2)
                    .children(self.lacks()),
            )
            .child(start)
            .into_any_element()
    }
}

impl Render for Permissions {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = self.language;
        let rows: Vec<SettingRow> = (0..Need::ALL.len()).map(|at| self.row(at, cx)).collect();
        let foot = self.foot(cx);
        let theme = cx.theme();
        let (colors, family) = (theme.colors(), theme.font_family());
        let page = div().id("page").size_full().overflow_y_scroll().child(
            div()
                .flex()
                .flex_col()
                .w_full()
                .gap(px(tokens::SPACE_4))
                .p(px(tokens::SPACE_6))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(tokens::SPACE_1))
                        .child(
                            div()
                                .text_size(px(tokens::TEXT_XL))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(l.pick(
                                    "Aloud needs your permission",
                                    "Aloud a besoin de votre accord",
                                )),
                        )
                        .child(div().text_color(colors.ink_2).child(l.pick(
                            "macOS asks you before an application can listen, act in the others or see the screen. Take them from the top. You can change your mind at any time in System Settings, under Privacy & Security.",
                            "macOS vous demande votre accord avant qu'une application puisse écouter, agir dans les autres ou voir l'écran. Allez de haut en bas. Vous pouvez changer d'avis à tout moment dans Réglages Système, sous Confidentialité et sécurité.",
                        ))),
                )
                .child(rows.into_iter().fold(Card::new(), Card::child))
                .child(foot),
        );
        div()
            .size_full()
            .bg(colors.canvas)
            .font_family(family)
            .text_size(px(tokens::TEXT_MD))
            .text_color(colors.ink)
            .child(ScrollArea::element("page-area", page).fill())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_astray_until_it_is_among_the_applications() {
        let is = |program: &str| astray(std::path::Path::new(program));
        assert!(is("/private/var/folders/x/T/AppTranslocation/1F/d/Aloud.app/Contents/MacOS/aloud"));
        assert!(is("/Volumes/Aloud/Aloud.app/Contents/MacOS/aloud"));
        assert!(!is("/Applications/Aloud.app/Contents/MacOS/aloud"));
    }

    #[test]
    fn what_the_user_does_without_is_not_asked_again() {
        assert!(!asks(&[], ""));
        assert!(asks(&[Need::Screen], ""));
        assert!(!asks(&[Need::Screen], "screen\n"));
        assert!(asks(&[Need::Screen, Need::Acting], "screen\n"));
        // It is of no use without hearing.
        assert!(asks(&[Need::Microphone], "microphone\n"));
    }

    #[test]
    fn what_was_allowed_since_is_asked_again_once_it_is_taken_back() {
        let without = still_without("screen\nacting\n", &[Need::Acting]);
        assert_eq!(without, "acting\n");
        assert!(asks(&[Need::Screen], &without));
        assert_eq!(still_without("", &[Need::Screen]), "");
    }

    #[test]
    fn the_screen_is_asked_for_last() {
        assert_eq!(Need::ALL[HEARS], Need::Microphone);
        assert_eq!(Need::ALL[ACTS], Need::Acting);
        assert_eq!(Need::ALL[SEES_IT], Need::Screen);
        assert_eq!(SEES_IT, Need::ALL.len() - 1);
    }

    #[test]
    fn what_is_to_be_done_stands_out_one_at_a_time() {
        let next = |known: [Known; 3]| {
            Permissions::still(PathBuf::new(), Language::English, false, known).comes_next()
        };
        let allowed = Known { allowed: true, ..Known::default() };
        let later = Known { asked: true, next: true, ..Known::default() };
        let asked = Known { asked: true, ..Known::default() };
        assert_eq!(next([Known::default(); 3]), Some(HEARS));
        assert_eq!(next([allowed, asked, Known::default()]), Some(ACTS));
        assert_eq!(next([allowed, allowed, asked]), Some(SEES_IT));
        assert_eq!(next([allowed, allowed, later]), None);
    }
}
