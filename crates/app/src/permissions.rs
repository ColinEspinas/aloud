//! The window of what the user has to allow, on the systems that ask them:
//! macOS, for the microphone, the screen, and acting in the other
//! applications.
//!
//! It comes before anything else: a microphone opened before it is allowed
//! stays silent, and macOS only lets an application see the screen from its
//! next start. So the application starts again once the user is done here.

use crate::{preferences::row::SettingRow, words};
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
use std::{fs, path::PathBuf, time::Duration};

const WIDTH: f32 = 560.;
const HEIGHT: f32 = 560.;
/// How often what is allowed is looked at: the user changes it in another
/// application.
const LOOK: Duration = Duration::from_millis(500);
/// Where what the user does without is kept.
const WITHOUT: &str = "without.txt";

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

/// Whether macOS runs a copy of it from a place of its own, as it does when
/// it is opened from its disk image or from the downloads: what is allowed
/// there is lost by the next start.
fn astray(program: &std::path::Path) -> bool {
    let program = program.to_string_lossy();
    program.contains("/AppTranslocation/") || program.starts_with("/Volumes/Aloud")
}

/// Whether the application has to wait for the user to allow something.
pub fn wait(folder: &std::path::Path) -> bool {
    let missing: Vec<Need> = Need::ALL.into_iter().filter(|need| !access::has(*need)).collect();
    let without = fs::read_to_string(folder.join(WITHOUT)).unwrap_or_default();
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
}

pub struct Permissions {
    folder: PathBuf,
    language: Language,
    known: [Known; 3],
    /// The application runs already: this was opened from its settings.
    running: bool,
    /// It isn't where it has to be for what is allowed to last.
    astray: bool,
}

/// Opens the window.
pub fn open(folder: PathBuf, language: Language, running: bool, cx: &mut App) {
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
                cx.quit();
                true
            });
        }
        cx.new(|cx| Permissions::new(folder, language, running, cx))
    });
    cx.spawn(async move |cx| match opening.await {
        Ok(_) => cx.update(|cx| cx.activate(true)),
        Err(error) => {
            log::error!("the window of the permissions couldn't be opened: {error:#}");
            if !running {
                cx.update(|cx| cx.quit());
            }
        }
    })
    .detach();
}

impl Permissions {
    fn new(folder: PathBuf, language: Language, running: bool, cx: &mut Context<Self>) -> Self {
        cx.spawn(async move |this, cx| {
            loop {
                let looked = this.update(cx, |this: &mut Self, cx| {
                    let before = this.known;
                    for (known, need) in this.known.iter_mut().zip(Need::ALL) {
                        known.allowed = access::has(need);
                    }
                    if this.known != before {
                        cx.notify();
                    }
                });
                if looked.is_err() {
                    break;
                }
                cx.background_executor().timer(LOOK).await;
            }
        })
        .detach();
        Self::still(folder, language, running, Need::ALL.map(|need| Known {
            allowed: access::has(need),
            asked: false,
        }))
    }

    /// One that only shows what it is given.
    pub fn still(folder: PathBuf, language: Language, running: bool, known: [Known; 3]) -> Self {
        Self {
            folder,
            language,
            known,
            running,
            astray: std::env::current_exe().is_ok_and(|program| astray(&program)),
        }
    }

    fn ask(&mut self, at: usize, cx: &mut Context<Self>) {
        let need = Need::ALL[at];
        if self.known[at].asked || access::refused(need) {
            access::show(need);
        } else {
            access::ask(need);
        }
        self.known[at].asked = true;
        cx.notify();
    }

    /// Starts the application again, with what is allowed now.
    fn start(&mut self, cx: &mut Context<Self>) {
        // What was just allowed for the screen isn't known before the next
        // start: it isn't something the user does without.
        let without: String = self
            .known
            .iter()
            .zip(Need::ALL)
            .filter(|(known, _)| !known.allowed && !known.asked)
            .map(|(_, need)| format!("{}\n", name(need)))
            .collect();
        if let Err(error) = fs::write(self.folder.join(WITHOUT), without) {
            log::warn!("permissions: the choice couldn't be kept: {error}");
        }
        cx.restart();
    }

    fn row(&self, at: usize, cx: &mut Context<Self>) -> SettingRow {
        let l = self.language;
        let need = Need::ALL[at];
        let Known { allowed, asked } = self.known[at];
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
                l.pick(
                    "To see what you are talking about.",
                    "Pour voir ce dont vous parlez.",
                ),
            ),
            Need::Acting => (
                l.pick("Accessibility", "Accessibilité"),
                l.pick(
                    "To read the windows, click and type for you.",
                    "Pour lire les fenêtres, cliquer et écrire pour vous.",
                ),
            ),
        };
        let hint = if allowed || !asked {
            hint.to_string()
        } else {
            let more = match need {
                Need::Microphone => l.pick(
                    "Answer the question macOS asks.",
                    "Répondez à la question de macOS.",
                ),
                Need::Screen => l.pick(
                    "Turn Aloud on in the list of the settings, then come back here. It counts from the next start.",
                    "Activez Aloud dans la liste des réglages, puis revenez ici. Cela compte à partir du prochain démarrage.",
                ),
                Need::Acting => l.pick(
                    "Turn Aloud on in the list of the settings, then come back here.",
                    "Activez Aloud dans la liste des réglages, puis revenez ici.",
                ),
            };
            format!("{hint} {more}")
        };
        let control = if allowed {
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
                .size(ButtonSize::Md)
                .on_click(cx.listener(move |this, _, _, cx| this.ask(at, cx)))
                .into_any_element()
        };
        SettingRow::new(title, hint, control).divided(at + 1 < Need::ALL.len())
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
        let [hears, sees, acts] = self.known.map(|known| known.allowed || known.asked);
        match (hears, sees, acts) {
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
        let hears = self.known[0].allowed;
        let start = Button::new("start")
            .label(if self.running {
                l.pick("Start Aloud again", "Redémarrer Aloud")
            } else {
                l.pick("Start Aloud", "Démarrer Aloud")
            })
            .variant(ButtonVariant::Primary)
            .size(ButtonSize::Md)
            .disabled(!hears || self.astray)
            .on_click(cx.listener(|this, _, _, cx| this.start(cx)));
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
                            "macOS asks you before an application can listen, see the screen or act in the others. You can change your mind at any time in System Settings, under Privacy & Security.",
                            "macOS vous demande votre accord avant qu'une application puisse écouter, voir l'écran ou agir dans les autres. Vous pouvez changer d'avis à tout moment dans Réglages Système, sous Confidentialité et sécurité.",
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
}
