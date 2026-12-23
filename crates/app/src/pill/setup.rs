//! What is missing before the user can talk, and the button that brings it.

use super::{Pill, card::Pops};
use crate::words;
use agents::{AgentKind, install::Progress as Installing};
use conversation::{
    Command, Settings,
    engine::{Agent, Shown},
    french,
};
use fndn::{ActiveTheme as _, Button, ButtonSize, ButtonVariant, Progress, ProgressSize, tokens};
use gpui::{
    AnyElement, Context, FontWeight, IntoElement as _, ParentElement as _, Styled as _, div,
    prelude::FluentBuilder as _, px,
};
use speech::{Language, models::Model};

/// What a button of a step does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Does {
    InstallAgent,
    SignIn,
    TryAgain,
    DownloadModels,
}

impl Does {
    pub fn command(self) -> Command {
        match self {
            Self::InstallAgent => Command::InstallAgent,
            Self::SignIn => Command::SignIn,
            Self::TryAgain => Command::TryAgain,
            Self::DownloadModels => Command::DownloadModels,
        }
    }
}

/// One thing to do.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Step {
    pub title: String,
    pub why: String,
    /// The button, unless it is under way.
    pub action: Option<(&'static str, Does)>,
    /// How far it is, when it is under way.
    pub progress: Option<Option<f32>>,
    /// What the user is to know of before they do it, and where it is.
    pub terms: Option<(&'static str, &'static str)>,
    /// It should have worked.
    pub wrong: bool,
}

impl Step {
    /// The same, when it was asked for and didn't come.
    pub fn failed(self, why: &str, language: Language) -> Self {
        let again = language.pick("Try again", "Réessayer");
        Self {
            why: why.into(),
            action: self.action.map(|(_, does)| (again, does)),
            wrong: true,
            ..self
        }
    }
}

/// The terms of the voice: they bind who uses it, so they are to be told.
const VOICE_TERMS: &str = "https://huggingface.co/Supertone/supertonic-3/blob/main/LICENSE";

/// Whether what the user says can be understood already.
pub fn hears(shown: &Shown) -> bool {
    ![Model::Recogniser, Model::Activity]
        .iter()
        .any(|model| shown.missing.contains(model))
}

/// What is asked of the user first, and whether they did it and it is under
/// way.
pub fn wanted(shown: &Shown) -> Option<(Does, bool)> {
    match shown.agent {
        Agent::Missing => Some((Does::InstallAgent, false)),
        Agent::Installing(_) => Some((Does::InstallAgent, true)),
        Agent::SignedOut => Some((Does::SignIn, false)),
        Agent::SigningIn => Some((Does::SignIn, true)),
        // It says why itself.
        Agent::Failed(_) => None,
        Agent::Starting | Agent::Ready => (!shown.missing.is_empty()).then(|| {
            let comes = shown.missing.iter().all(|model| shown.coming.contains(model));
            (Does::DownloadModels, comes)
        }),
    }
}

/// Why the user is still asked to sign in, when nothing more is known.
pub fn not_signed_in(language: Language) -> &'static str {
    language.pick("You aren't signed in yet.", "Vous n'êtes pas encore connecté.")
}

/// Why the microphone or the speakers aren't used.
pub fn no_sound(shown: &Shown, settings: &Settings) -> Option<Step> {
    Some(Step {
        title: settings
            .manner
            .language
            .pick("No sound", "Pas de son")
            .into(),
        why: shown.devices.clone()?,
        wrong: true,
        ..Step::default()
    })
}

/// The first thing missing: one at a time, the agent then the models.
pub fn step(shown: &Shown, settings: &Settings) -> Option<Step> {
    agent(shown, settings).or_else(|| models(shown, settings))
}

/// What there is to download for it, when that is known before it is asked
/// for: it is worth a thought on a slow connection.
fn weighs(kind: AgentKind) -> Option<u32> {
    match kind {
        AgentKind::ClaudeCode if cfg!(target_os = "macos") => Some(230),
        AgentKind::ClaudeCode if cfg!(windows) => Some(180),
        _ => None,
    }
}

fn agent(shown: &Shown, settings: &Settings) -> Option<Step> {
    let language = settings.manner.language;
    let kind = settings.agent();
    let name = kind.name();
    // The others sign in in a terminal of their own.
    let in_browser = kind == AgentKind::ClaudeCode;
    let try_again = Some((language.pick("Try again", "Réessayer"), Does::TryAgain));
    Some(match &shown.agent {
        Agent::Missing => Step {
            title: language.pick(format!("Install {name}"), format!("Installer {name}")),
            why: match kind.install_note() {
                "" => language.pick(
                    "The agent you talk to. It uses the account you sign in with.",
                    "L'agent à qui vous parlez. Il utilise le compte avec lequel vous vous connectez.",
                ),
                _ => language.pick(
                    "The agent you talk to. It needs Node.js.",
                    "L'agent à qui vous parlez. Il lui faut Node.js.",
                ),
            }
            .to_string()
                + &weighs(kind).map_or(String::new(), |size| {
                    language.pick(
                        format!(" About {size} MB to download."),
                        format!(" Environ {size}\u{a0}Mo à télécharger."),
                    )
                }),
            action: Some((language.pick("Install", "Installer"), Does::InstallAgent)),
            ..Step::default()
        },
        Agent::Installing(progress) => Step {
            title: language.pick(format!("Installing {name}"), format!("Installation de {name}")),
            why: language.pick("It takes a moment.", "Cela prend un instant.").into(),
            progress: Some(match progress {
                Installing::Downloading { done, total: Some(total) } if *total > 0 => {
                    Some(*done as f32 / *total as f32)
                }
                _ => None,
            }),
            ..Step::default()
        },
        // Only the user can, with a command of their own.
        Agent::SignedOut if !kind.signs_in() => Step {
            title: language.pick(format!("Sign in to {name}"), format!("Se connecter à {name}")),
            why: french::told_in(language, &kind.signed_out()),
            action: try_again,
            ..Step::default()
        },
        Agent::SignedOut => Step {
            title: language.pick(format!("Sign in to {name}"), format!("Se connecter à {name}")),
            why: if in_browser {
                language.pick(
                    "The page to sign in opens in your browser.",
                    "La page de connexion s'ouvre dans votre navigateur.",
                )
            } else {
                language.pick(
                    "A terminal opens, where you sign in.",
                    "Un terminal s'ouvre, où vous vous connectez.",
                )
            }
            .into(),
            action: Some((language.pick("Sign in", "Se connecter"), Does::SignIn)),
            ..Step::default()
        },
        Agent::SigningIn => Step {
            title: language.pick(format!("Signing in to {name}"), format!("Connexion à {name}")),
            why: if in_browser {
                language.pick(
                    "Finish in your browser. If you signed in there already, try again.",
                    "Terminez dans votre navigateur. Si c'est déjà fait, réessayez.",
                )
            } else {
                language.pick(
                    "Finish in the terminal, then try again.",
                    "Terminez dans le terminal, puis réessayez.",
                )
            }
            .into(),
            action: try_again,
            ..Step::default()
        },
        Agent::Failed(why) => Step {
            title: language
                .pick(format!("{name} can't be used"), format!("{name} est inutilisable")),
            why: why.trim().into(),
            action: try_again,
            wrong: true,
            ..Step::default()
        },
        Agent::Starting | Agent::Ready => return None,
    })
}

fn models(shown: &Shown, settings: &Settings) -> Option<Step> {
    let language = settings.manner.language;
    // What nobody asked for yet is offered first, whatever is coming.
    let (coming, offered): (Vec<Model>, Vec<Model>) = shown
        .missing
        .iter()
        .partition(|model| shown.coming.contains(model));
    let offers = !offered.is_empty();
    let missing = if offers { offered } else { coming };
    if missing.is_empty() {
        return None;
    }
    // It hears already: only the voice chosen is to come.
    let voice = !missing.contains(&Model::Recogniser);
    // What tells a voice from another comes with what hears.
    let speaker = (!voice && !shown.there.contains(&Model::Speaker)).then_some(Model::Speaker);
    let bytes = missing.iter().chain(&speaker).map(|model| model.size()).sum();
    Some(Step {
        title: match (voice, offers) {
            (true, true) => language.pick("The voice you chose", "La voix choisie"),
            (true, false) => language.pick("Downloading the voice", "La voix se télécharge"),
            _ => language
                .pick("Hear and speak on this computer", "Écouter et parler sur cet ordinateur"),
        }
        .into(),
        why: format!(
            "{} {}",
            words::megabytes(bytes, language),
            if voice {
                language.pick("to download once.", "à télécharger une fois.")
            } else {
                language.pick(
                    "to download once. What you say is then understood here, and not sent anywhere as sound.",
                    "à télécharger une fois. Votre voix est ensuite comprise ici, sans envoyer de son.",
                )
            }
        ),
        action: offers.then(|| (language.pick("Download", "Télécharger"), Does::DownloadModels)),
        progress: if offers { None } else { Some(shown.downloading) },
        terms: missing.contains(&Model::Voice).then_some((
            language.pick(
                "The voice may not be used to deceive, or to pass for someone. By downloading it, you accept its terms.",
                "La voix ne doit pas servir à tromper, ni à se faire passer pour quelqu'un. En la téléchargeant, vous acceptez ses conditions.",
            ),
            VOICE_TERMS,
        )),
        wrong: false,
    })
}

impl Pill {
    pub(super) fn step(&self, step: &Step, pops: &Pops, cx: &mut Context<Self>) -> AnyElement {
        let colors = cx.theme().colors();
        let read = self
            .home
            .read(cx)
            .language()
            .pick("Read the terms", "Lire les conditions");
        let terms = step.terms;
        let body = |text: String| {
            div()
                .text_size(px(tokens::TEXT_SM))
                .line_height(px(19.5))
                .text_color(colors.ink_2)
                .child(text)
        };
        let live = pops.live;
        div()
            .flex()
            .flex_col()
            .gap(px(tokens::SPACE_1))
            .p(px(tokens::SPACE_3))
            .pt(px(8.))
            .child(pops.part(0, self.title(step.title.clone(), cx)))
            .child(pops.part(1, body(step.why.clone())))
            .when_some(step.progress, |all, progress| {
                let bar = Progress::new("setup", progress)
                    .named(step.title.clone())
                    .size(ProgressSize::Sm);
                all.child(pops.part(2, div().w_full().pt(px(tokens::SPACE_2)).child(bar)))
            })
            .when_some(terms, |all, (terms, _)| {
                all.child(pops.part(2, body(terms.into())))
            })
            .when_some(step.action, |all, (label, does)| {
                all.child(
                    div()
                        .flex()
                        .justify_end()
                        .gap(px(6.))
                        .pt(px(tokens::SPACE_2))
                        .when_some(terms, |buttons, (_, address)| {
                            buttons.child(
                                pops.pressed(
                                    3,
                                    Button::new("terms")
                                        .label(read)
                                        .variant(ButtonVariant::Ghost)
                                        .size(ButtonSize::Sm)
                                        .on_click(move |_, _, cx| cx.open_url(address)),
                                ),
                            )
                        })
                        .child(
                            pops.pressed(
                                4,
                                Button::new("set-up")
                                    .label(label)
                                    .variant(ButtonVariant::Primary)
                                    .size(ButtonSize::Sm)
                                    .on_click(cx.listener(move |pill, _, _, cx| {
                                        if live {
                                            pill.home.read(cx).tell(does.command());
                                        }
                                    })),
                            ),
                        ),
                )
            })
            .into_any_element()
    }

    /// The first line of a card: it keeps clear of the button at its corner.
    pub(super) fn title(&self, title: String, cx: &Context<Self>) -> AnyElement {
        div()
            .pr(px(28.))
            .text_size(px(tokens::TEXT_MD))
            .line_height(px(20.))
            .font_weight(FontWeight::MEDIUM)
            .text_color(cx.theme().colors().ink)
            .child(title)
            .into_any_element()
    }
}
