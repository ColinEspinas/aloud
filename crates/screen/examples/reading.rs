//! What is read in a picture, and how long it takes.
//!
//!   cargo run --release -p screen --example reading -- <picture.bmp> [scale]
//!
//! The picture is one of 32 bits a pixel, from the top down or the bottom up.

use screen::{
    machine::{Area, Pixels},
    reading,
};
use std::time::Instant;

fn main() {
    let mut arguments = std::env::args().skip(1);
    let file = arguments.next().expect("a picture");
    let scale = arguments.next().and_then(|scale| scale.parse().ok()).unwrap_or(1.);
    let bytes = std::fs::read(file).expect("the picture can't be read");
    let number = |at: usize| i32::from_le_bytes(bytes[at..at + 4].try_into().expect("a picture"));
    let (from, width, height) = (number(10) as usize, number(18), number(22));
    assert_eq!(u16::from_le_bytes([bytes[28], bytes[29]]), 32, "it isn't of 32 bits");
    let long = width as usize * 4;
    let mut rows: Vec<&[u8]> =
        bytes[from..].chunks_exact(long).take(height.unsigned_abs() as usize).collect();
    if height > 0 {
        rows.reverse();
    }
    let pixels = Pixels { width: width as u32, height: height.unsigned_abs(), bytes: rows.concat() };
    let area = Area { x: 0, y: 0, width, height: height.abs() };
    let Some(computer) = screen::this_computer() else {
        return println!("nothing can be done here");
    };
    for _ in 0..4 {
        let start = Instant::now();
        let lines = computer.read(&pixels, area, scale);
        println!("{} lines in {:?}", lines.len(), start.elapsed());
    }
    for one in reading::untold(computer.read(&pixels, area, scale), &[], area) {
        println!("{:?} at {},{} {}x{}", one.name, one.area.x, one.area.y, one.area.width, one.area.height);
    }
}
