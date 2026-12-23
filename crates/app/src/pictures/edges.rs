//! The bar at each place of the screen, with each thing it can hold: what
//! opens does so where there is room.

use super::{
    film::{self, Tells, WIDE, HIGH, scene, sheet, step},
    options, write,
};
use crate::{
    native::{Native, Screen},
    pill::{Goal, Print},
};
use conversation::settings::Place;
use fndn::Mode;
use gpui::{
    AppContext as _, AsyncApp, Context, Entity, IntoElement, ParentElement as _, Render,
    Styled as _, Window, div, px, rgb,
};
use image::imageops::{self, FilterType};
use screen::machine::Area;
use speech::Language;
use std::path::Path;

pub async fn all(folder: &Path, cx: &mut AsyncApp) -> anyhow::Result<()> {
    let tells = Tells(Language::English);
    let shown = [
        "waits", "over", "speaks", "field, words", "asks", "asks to run", "told", "answered", "noted",
        "asks, noted",
    ];
    for (mode, light) in [(Mode::Light, "light"), (Mode::Dark, "dark")] {
        for place in Place::ALL {
            let mut pictures = Vec::new();
            for mut scene in tells.states() {
                if !shown.contains(&scene.name) {
                    continue;
                }
                scene.place = place;
                let whole = (0., 0., WIDE, HIGH);
                for picture in film::play(&scene, Language::English, mode, whole, cx).await? {
                    let (wide, high) = (picture.width() / 2, picture.height() / 2);
                    pictures.push(imageops::resize(&picture, wide, high, FilterType::Triangle));
                }
            }
            let name = format!("edge-{light}-{place:?}.png");
            sheet(&pictures, 3, mode).save(folder.join(name))?;
        }
    }
    // As they open, from the bottom and from a side.
    for (place, part) in [
        (Place::Bottom, (270., 380., 500., 240.)),
        (Place::Left, (0., 190., 420., 240.)),
        (Place::TopRight, (620., 0., 420., 240.)),
    ] {
        let mut opens = scene(
            "opens",
            vec![
                step(0, tells.speaks("Done, both are gone")),
                step(700, tells.grave()),
                step(1900, tells.speaks("Done, both are gone")),
            ],
            [700, 740, 780, 820, 860, 920, 1000, 1200, 1700, 1940, 1980, 2020, 2060, 2120, 2300].into(),
        );
        opens.place = place;
        let pictures = film::play(&opens, Language::English, Mode::Light, part, cx).await?;
        sheet(&pictures, 5, Mode::Light).save(folder.join(format!("edge-film-{place:?}.png")))?;
    }
    // At rest, then in the user's hand.
    for (mode, light) in [(Mode::Light, "light"), (Mode::Dark, "dark")] {
        let mut pictures = Vec::new();
        for shown in [tells.speaks("Done, both are gone"), tells.grave()] {
            let mut steps = vec![step(0, shown.clone()), step(1500, shown)];
            steps[1].held = true;
            let lifts = scene("lifts", steps, vec![1490, 2400]);
            let part = (320., 0., 400., 130.);
            pictures.extend(film::play(&lifts, Language::English, mode, part, cx).await?);
        }
        sheet(&pictures, 2, mode).save(folder.join(format!("held-{light}.png")))?;
    }
    // Where it would land, over what is light and what is dark.
    for (mode, light) in [(Mode::Light, "light"), (Mode::Dark, "dark")] {
        cx.update(|cx| fndn::Theme::set_mode(mode, cx));
        let window = cx
            .update(|cx| {
                cx.open_window(options(840., 220.), |_, cx| cx.new(Grounds::new))
            })
            .await?;
        let (native, scale) =
            window.update(cx, |_, window, _| (Native::of(window), window.scale_factor()))?;
        if let Some(native) = native {
            let long = |points: f32| (points * scale) as i32;
            native.place(Area { x: 0, y: 0, width: long(840.), height: long(220.) });
        }
        write(&folder.join(format!("landing-{light}.png")), window, cx).await?;
    }
    Ok(())
}

/// The shape of what lands, for the bar and for a card, on two grounds.
struct Grounds([(Goal, Entity<Print>); 2]);

impl Grounds {
    fn new(cx: &mut Context<Self>) -> Self {
        let whole = Area { x: 0, y: 0, width: 1000, height: 600 };
        let screen = Screen { whole, free: whole, scale: 1., known: 0 };
        Self([((148., 36.), 18.), ((200., 140.), 14.)].map(|(long, radius)| {
            let goal = Goal { screen, place: Place::Top, long, radius };
            (goal, cx.new(|_| Print::of(goal)))
        }))
    }
}

impl Render for Grounds {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let ground = |ground: u32| {
            let prints = self.0.iter().map(|(goal, print)| {
                div().w(px(goal.long.0 + 4.)).h(px(goal.long.1 + 4.)).child(print.clone())
            });
            div().w(px(420.)).h_full().p(px(12.)).flex().gap(px(16.)).bg(rgb(ground)).children(prints)
        };
        div().size_full().flex().child(ground(0xF2F3F5)).child(ground(0x24262B))
    }
}
