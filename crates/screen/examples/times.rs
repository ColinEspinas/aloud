//! How long it takes to look at this computer. It says how much there is,
//! never what: nothing of the screen is written anywhere.

use screen::{
    picture::Sharpness,
    view::{Looker, Wanted},
};
use std::time::Instant;

fn main() {
    let Some(computer) = screen::this_computer() else {
        return println!("nothing can be done here");
    };
    for display in computer.displays() {
        println!("{display:?}");
    }
    let mut looker = Looker::default();
    for (name, sharpness) in [("fine", Sharpness::FINE), ("usual", Sharpness::USUAL)] {
        for _ in 0..3 {
            let start = Instant::now();
            let view = looker.look(
                &*computer,
                Wanted {
                    sharpness,
                    picture: true,
                },
                None,
            );
            let took = start.elapsed();
            match view {
                Ok(view) => println!(
                    "{name}: {took:?}, {} elements and {} left out, {} other windows, {}x{}, {} KB, {} letters",
                    view.elements.len(),
                    view.left_out,
                    view.others.len(),
                    view.sight.width,
                    view.sight.height,
                    view.picture.as_ref().map_or(0, |p| p.bytes.len() / 1024),
                    view.told().len(),
                ),
                Err(error) => println!("{name}: {error}"),
            }
        }
    }
    for (at, frame) in computer.frames().into_iter().enumerate() {
        if frame.minimised {
            continue;
        }
        let start = Instant::now();
        let found = computer.elements(frame.id, frame.area).len();
        let elements = start.elapsed();
        let start = Instant::now();
        let length = computer.text(frame.id).len();
        println!(
            "window {at}: {found} elements in {elements:?}, {length} letters in {:?}",
            start.elapsed()
        );
    }
    let area = computer.displays()[0].area;
    let start = Instant::now();
    let taken = computer.pixels(area).map(|pixels| pixels.bytes.len());
    println!("pixels: {taken:?} in {:?}", start.elapsed());
}
