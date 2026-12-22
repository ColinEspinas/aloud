//! What is missing before the user can talk, and the button that brings it.

use super::Pill;
use crate::words;
use agents::install::Progress as Installing;
use conversation::{Command, engine::Agent};
use speech::models::Model;
use fndn::{
    ActiveTheme as _, Button, ButtonSize, ButtonVariant, Progress, ProgressSize, tokens,
};
use gpui::{
    AnyElement, Context, FontWeight, IntoElement, ParentElement as _, SharedString, Styled as _,
    div, prelude::FluentBuilder as _, px,
};

/// One thing to do.
pub(super) struct Step {
    title: SharedString,
    why: SharedString,
    /// The button, unless it is under way.
    pub(super) action: Option<(&'static str, Command)>,
    /// How far it is, when it is under way.
    progress: Option<Option<f32>>,
    /// What the user is to know of before they do it, and where it is.
    terms: Option<(&'static str, &'static str)>,
}

/// The terms of the voice: they bind who uses it, so they are to be told.
const VOICE_TERMS: &str = "https://huggingface.co/Supertone/supertonic-3/blob/main/LICENSE";

impl Pill {
    /// The first thing missing: one at a time, the agent then the models.
    pub(super) fn step(&self, cx: &Context<Self>) -> Option<Step> {
        let home = self.home.read(cx);
        let language = home.language();
        let kind = home.settings.agent();
        let name = kind.name();
        let agent = match &home.shown.agent {
            Agent::Missing => Some(Step {
                title: language
                    .pick(format!("Install {name}"), format!("Installer {name}"))
                    .into(),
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
                .into(),
                action: Some((language.pick("Install", "Installer"), Command::InstallAgent)),
                progress: None,
                terms: None,
            }),
            Agent::Installing(progress) => Some(Step {
                title: language
                    .pick(format!("Installing {name}"), format!("Installation de {name}"))
                    .into(),
                why: language.pick("It takes a moment.", "Cela prend un instant.").into(),
                action: None,
                progress: Some(match progress {
                    Installing::Downloading {
                        done,
                        total: Some(total),
                    } if *total > 0 => Some(*done as f32 / *total as f32),
                    _ => None,
                }),
                terms: None,
            }),
            Agent::SignedOut => Some(Step {
                title: language
                    .pick(format!("Sign in to {name}"), format!("Se connecter à {name}"))
                    .into(),
                why: language
                    .pick(
                        "The page to sign in opens in your browser.",
                        "La page de connexion s'ouvre dans votre navigateur.",
                    )
                    .into(),
                action: Some((language.pick("Sign in", "Se connecter"), Command::SignIn)),
                progress: None,
                terms: None,
            }),
            Agent::SigningIn => Some(Step {
                title: language
                    .pick(
                        format!("Signing in to {name}"),
                        format!("Connexion à {name}"),
                    )
                    .into(),
                why: language
                    .pick(
                        "Finish in your browser. If you signed in there already, try again.",
                        "Terminez dans votre navigateur. Si c'est déjà fait, réessayez.",
                    )
                    .into(),
                action: Some((language.pick("Try again", "Réessayer"), Command::Anew)),
                progress: None,
                terms: None,
            }),
            Agent::Failed(why) => Some(Step {
                title: language
                    .pick(
                        format!("{name} can't be used"),
                        format!("{name} est inutilisable"),
                    )
                    .into(),
                why: why.clone().into(),
                action: Some((language.pick("Try again", "Réessayer"), Command::Anew)),
                progress: None,
                terms: None,
            }),
            Agent::Starting | Agent::Ready => None,
        };
        if agent.is_some() {
            return agent;
        }
        // What nobody asked for yet is offered first, whatever is coming.
        let (coming, offered): (Vec<Model>, Vec<Model>) = home
            .shown
            .missing
            .iter()
            .partition(|model| home.shown.coming.contains(model));
        let offers = !offered.is_empty();
        let missing = if offers { offered } else { coming };
        if missing.is_empty() {
            return None;
        }
        let bytes = missing.iter().map(|model| model.size()).sum();
        // It hears already: only the voice chosen is to come.
        let voice = !missing.contains(&Model::Recogniser);
        Some(Step {
            title: if voice {
                language.pick("The voice you chose", "La voix choisie")
            } else {
                language.pick("Hear and speak on this computer", "Écouter et parler sur cet ordinateur")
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
            )
            .into(),
            action: offers
                .then(|| (language.pick("Download", "Télécharger"), Command::DownloadModels)),
            progress: if offers {
                None
            } else {
                Some(home.shown.downloading)
            },
            terms: missing.contains(&Model::Voice).then_some((
                language.pick(
                    "The voice may not be used to deceive, or to pass for someone. By downloading it, you accept its terms.",
                    "La voix ne doit pas servir à tromper, ni à se faire passer pour quelqu'un. En la téléchargeant, vous acceptez ses conditions.",
                ),
                VOICE_TERMS,
            )),
        })
    }

    pub(super) fn setup(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let colors = cx.theme().colors();
        let device = self.home.read(cx).shown.devices.clone();
        let step = self.step(cx).or_else(|| {
            let language = self.home.read(cx).language();
            Some(Step {
                title: language
                    .pick("No sound", "Pas de son")
                    .into(),
                why: device?.into(),
                action: None,
                progress: None,
                terms: None,
            })
        })?;
        let terms = step.terms;
        let read = self
            .home
            .read(cx)
            .language()
            .pick("Read the terms", "Lire les conditions");
        Some(
            div()
                .flex()
                .flex_col()
                .gap(px(tokens::SPACE_1))
                .p(px(tokens::SPACE_3))
                .text_size(px(tokens::TEXT_SM))
                .child(div().font_weight(FontWeight::MEDIUM).child(step.title))
                .child(div().text_color(colors.ink_2).child(step.why))
                .when_some(step.progress, |step, progress| {
                    step.child(
                        div()
                            .pt(px(tokens::SPACE_2))
                            .child(Progress::new("setup", progress).size(ProgressSize::Sm)),
                    )
                })
                .when_some(terms, |step, (terms, _)| {
                    step.child(div().text_color(colors.ink_2).child(terms))
                })
                .when_some(step.action, |step, (label, command)| {
                    let command = std::cell::Cell::new(Some(command));
                    step.child(
                        div().flex().gap(px(tokens::SPACE_2)).pt(px(tokens::SPACE_2)).child(
                            Button::new("set-up")
                                .label(label)
                                .variant(ButtonVariant::Primary)
                                .size(ButtonSize::Sm)
                                .on_click(cx.listener(move |pill, _, _, cx| {
                                    if let Some(command) = command.take() {
                                        pill.home.read(cx).tell(command);
                                    }
                                })),
                        )
                        .when_some(terms, |buttons, (_, address)| {
                            buttons.child(
                                Button::new("terms")
                                    .label(read)
                                    .variant(ButtonVariant::Ghost)
                                    .size(ButtonSize::Sm)
                                    .on_click(move |_, _, cx| cx.open_url(address)),
                            )
                        }),
                    )
                })
                .into_any_element(),
        )
    }
}
