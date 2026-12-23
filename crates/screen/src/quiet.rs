//! Where there is room to write something on the screen: a part of it where
//! nothing is, near what the user looks at.
//!
//! The screen is cut into small tiles, each busy or not by how much its
//! pixels differ: letters, icons and lines make it so, a plain color, a soft
//! shadow or a sky don't. How many busy tiles a rectangle has is then known
//! at once, wherever it is, and all of them are tried.

use crate::machine::{Area, Pixels, Point};
use std::sync::{Mutex, PoisonError};

/// A place to write in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Quiet {
    pub area: Area,
    /// Nothing is there. When something is, words need a ground of their own.
    pub calm: bool,
    /// The color of what is under: red, green and blue.
    pub under: [u8; 3],
}

impl Quiet {
    /// Whether light words are to be written on it.
    pub fn is_dark(&self) -> bool {
        let [red, green, blue] = self.under;
        luma(blue, green, red) < 128
    }
}

/// What there is around, in the pixels of the desktop.
#[derive(Clone, Debug, PartialEq)]
pub struct Around {
    /// The screen the picture is of, and the pixels in one of its points.
    pub area: Area,
    pub scale: f32,
    /// The window in front.
    pub front: Option<Area>,
    pub pointer: Point,
    /// What is seen of the application's own windows, which the picture is
    /// without.
    pub ours: Vec<Area>,
}

/// The one of the application's own windows that is mostly clear, and what is
/// seen in it.
static CLEAR: Mutex<Option<(Area, Vec<Area>)>> = Mutex::new(None);

/// Tells that no more is seen of the application's window that is there than
/// `parts`: there is room beside them.
pub fn shows(window: Area, parts: Vec<Area>) {
    *CLEAR.lock().unwrap_or_else(PoisonError::into_inner) = Some((window, parts));
}

/// What is seen of the windows that are at `ours`.
pub(crate) fn seen(ours: Vec<Area>) -> Vec<Area> {
    let clear = CLEAR.lock().unwrap_or_else(PoisonError::into_inner);
    let Some((window, parts)) = &*clear else {
        return ours;
    };
    ours.into_iter()
        .flat_map(|area| if area == *window { parts.clone() } else { vec![area] })
        .collect()
}

/// The rooms looked for, in points: the first is the best, and what a
/// smaller one costs, as if it were that much of the screen's height further.
const ROOMS: [(f32, f32, f32); 6] = [
    (700., 236., 0.),
    (590., 236., 0.05),
    (700., 140., 0.1),
    (490., 236., 0.14),
    (590., 140., 0.18),
    (490., 140., 0.24),
];
/// The side of a tile, in points.
const TILE: f32 = 16.;
/// One pixel in this many, each way, is looked at.
const SPARSE: usize = 2;
/// How much lighter than its darkest pixel the lightest of a tile that isn't
/// busy is, at most.
const EVEN: u8 = 26;
/// The share of busy tiles bare words may be written over, when no place is
/// without any: a line between two rows, the edge of a picture.
const FEW: f32 = 0.05;
/// What is left free around the pointer, and at the edges of the screen: its
/// bars are there.
const POINTER: f32 = 56.;
const SIDE: f32 = 28.;
const TOP: f32 = 64.;
const BOTTOM: f32 = 72.;
/// The room an answer that is longer than the others may take under its top.
const DEEPEST: f32 = 330.;

fn luma(blue: u8, green: u8, red: u8) -> u8 {
    ((u32::from(blue) * 29 + u32::from(green) * 150 + u32::from(red) * 77) >> 8) as u8
}

/// How many busy tiles there are above and on the left of each, for those of
/// a rectangle to be counted at once.
struct Tiles {
    across: usize,
    down: usize,
    sums: Vec<u32>,
}

impl Tiles {
    /// Of `pixels`, in tiles of `side` of them. What is in `taken`, in tiles,
    /// is busy whatever it looks like.
    fn of(pixels: &Pixels, side: usize, taken: &[[usize; 4]]) -> Self {
        let (width, height) = (pixels.width as usize, pixels.height as usize);
        let (across, down) = (width / side, height / side);
        let mut busy = vec![false; across * down];
        for (row, busy) in busy.chunks_exact_mut(across.max(1)).enumerate() {
            let mut darkest = vec![u8::MAX; across];
            let mut lightest = vec![0u8; across];
            for y in (row * side..(row + 1) * side).step_by(SPARSE) {
                let line = &pixels.bytes[y * width * 4..][..across * side * 4];
                for (at, tile) in line.chunks_exact(side * 4).enumerate() {
                    let (mut dark, mut light) = (darkest[at], lightest[at]);
                    for pixel in tile.as_chunks::<{ 4 * SPARSE }>().0 {
                        let luma = luma(pixel[0], pixel[1], pixel[2]);
                        dark = dark.min(luma);
                        light = light.max(luma);
                    }
                    (darkest[at], lightest[at]) = (dark, light);
                }
            }
            for (at, busy) in busy.iter_mut().enumerate() {
                *busy = lightest[at].saturating_sub(darkest[at]) > EVEN;
            }
        }
        for &[left, top, right, bottom] in taken {
            for row in top..bottom.min(down) {
                busy[row * across..][left.min(across)..right.min(across)].fill(true);
            }
        }
        let mut sums = vec![0; (across + 1) * (down + 1)];
        for row in 0..down {
            let mut so_far = 0;
            for at in 0..across {
                so_far += u32::from(busy[row * across + at]);
                let above = sums[row * (across + 1) + at + 1];
                sums[(row + 1) * (across + 1) + at + 1] = above + so_far;
            }
        }
        Self { across, down, sums }
    }

    fn busy(&self, left: usize, top: usize, width: usize, height: usize) -> u32 {
        let at = |x: usize, y: usize| self.sums[y * (self.across + 1) + x];
        at(left + width, top + height) + at(left, top)
            - at(left + width, top)
            - at(left, top + height)
    }
}

/// Where to write on the screen `pixels` is the picture of: the calmest place
/// near the middle of the window in front, out of the way of the pointer and
/// of the application's own windows. `None` for a screen too small for any.
pub fn find(pixels: &Pixels, around: &Around) -> Option<Quiet> {
    // A picture may be finer than the places are counted.
    let fine = pixels.width as f32 / around.area.width.max(1) as f32;
    let scale = around.scale.max(0.5) * fine;
    let there = |at: i32| (at as f32 * fine) as i32;
    let here = |at: i32| (at as f32 / fine).round() as i32;
    let side = (TILE * scale).round() as usize;
    let (width, height) = (pixels.width as usize, pixels.height as usize);
    if width < side || height < side || pixels.bytes.len() < width * height * 4 {
        return None;
    }
    // The tiles that something is in, all around.
    let covered = |area: Area, more: f32| {
        let more = (more * scale) as i32;
        let tile = |at: i32| at.max(0) as usize / side;
        let (x, y) = (there(area.x - around.area.x), there(area.y - around.area.y));
        [
            tile(x - more),
            tile(y - more),
            tile(x + there(area.width) + more) + 1,
            tile(y + there(area.height) + more) + 1,
        ]
    };
    let whole = i64::from(around.area.width) * i64::from(around.area.height);
    let mut taken = vec![covered(
        Area {
            width: 1,
            height: 1,
            x: around.pointer.x,
            y: around.pointer.y,
        },
        POINTER,
    )];
    for ours in &around.ours {
        let Some(ours) = ours.within(around.area) else {
            continue;
        };
        // One that covers the screen is what is drawn over it.
        if i64::from(ours.width) * i64::from(ours.height) * 2 < whole {
            taken.push(covered(ours, 0.));
        }
    }
    let tiles = Tiles::of(pixels, side, &taken);

    let looked_at = around
        .front
        .and_then(|front| front.within(around.area))
        .unwrap_or(around.area);
    let middle = Point {
        x: there(looked_at.x - around.area.x + looked_at.width / 2),
        // A little above: it is where one looks first.
        y: there(looked_at.y - around.area.y + looked_at.height * 9 / 20),
    };
    let count = |points: f32| (points * scale / side as f32).ceil() as usize;
    let (first, top) = (count(SIDE), count(TOP));
    // The best of the calm ones, of those with little in them, of all.
    let mut found: [Option<(f32, Area)>; 3] = [None; 3];
    for (wide, high, less) in ROOMS {
        let (across, down) = (count(wide), count(high));
        let deepest = tiles
            .down
            .saturating_sub(count(DEEPEST).max(down + count(BOTTOM)));
        let last = tiles.across.saturating_sub(across + first);
        for row in top..=deepest {
            for at in first..=last {
                let busy = tiles.busy(at, row, across, down) as f32 / (across * down) as f32;
                let area = Area {
                    x: (at * side) as i32,
                    y: (row * side) as i32,
                    width: (across * side) as i32,
                    height: (down * side) as i32,
                };
                let far = area.middle();
                let far = f32::hypot((far.x - middle.x) as f32 * 0.8, (far.y - middle.y) as f32)
                    / height as f32;
                let (which, cost) = match busy {
                    0. => (0, far + less),
                    busy if busy <= FEW => (1, far + less + busy * 4.),
                    busy => (2, far + less + busy * 1.5),
                };
                if found[which].is_none_or(|(best, _)| cost < best) {
                    found[which] = Some((cost, area));
                }
            }
        }
    }
    let [calm, little, any] = found;
    let (area, calm) = calm
        .or(little)
        .map(|(_, area)| (area, true))
        .or(any.map(|(_, area)| (area, false)))?;
    Some(Quiet {
        area: Area {
            x: here(area.x) + around.area.x,
            y: here(area.y) + around.area.y,
            width: here(area.width),
            height: here(area.height),
        },
        calm,
        under: mean(pixels, area),
    })
}

/// The color of `area`, on the whole.
fn mean(pixels: &Pixels, area: Area) -> [u8; 3] {
    const SPARSE: usize = 8;
    let line = pixels.width as usize * 4;
    let (mut sums, mut count) = ([0u64; 3], 0u64);
    for y in (area.y as usize..(area.y + area.height) as usize).step_by(SPARSE) {
        let from = y * line + area.x as usize * 4;
        for pixel in pixels.bytes[from..from + area.width as usize * 4]
            .as_chunks::<{ 4 * SPARSE }>()
            .0
        {
            for (sum, of) in sums.iter_mut().zip([pixel[2], pixel[1], pixel[0]]) {
                *sum += u64::from(of);
            }
            count += 1;
        }
    }
    sums.map(|sum| (sum / count.max(1)) as u8)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    const WHOLE: Area = Area {
        x: 0,
        y: 0,
        width: 1920,
        height: 1080,
    };

    /// A screen of one color.
    fn plain(area: Area, color: u8) -> Pixels {
        Pixels {
            width: area.width as u32,
            height: area.height as u32,
            bytes: vec![color; area.width as usize * area.height as usize * 4],
        }
    }

    /// Something like a text, in `area` of the picture.
    fn written(pixels: &mut Pixels, area: Area, color: u8) {
        for y in area.y..area.y + area.height {
            for x in area.x..area.x + area.width {
                if y % 20 < 12 && (x * 7 + y * 3) % 5 < 2 {
                    let at = (y as usize * pixels.width as usize + x as usize) * 4;
                    pixels.bytes[at..at + 4].fill(color);
                }
            }
        }
    }

    fn around(area: Area) -> Around {
        Around {
            area,
            scale: 1.,
            front: None,
            pointer: Point {
                x: area.x + 5,
                y: area.y + 5,
            },
            ours: Vec::new(),
        }
    }

    fn area(x: i32, y: i32, width: i32, height: i32) -> Area {
        Area {
            x,
            y,
            width,
            height,
        }
    }

    #[test]
    fn on_an_empty_screen_it_is_near_the_middle() {
        let found = find(&plain(WHOLE, 250), &around(WHOLE)).expect("a place");
        assert!(found.calm && !found.is_dark());
        assert_eq!(found.under, [250; 3]);
        assert!((found.area.middle().x - 960).abs() < 20, "{found:?}");
        assert!((found.area.middle().y - 486).abs() < 20, "{found:?}");
        assert!(
            find(&plain(WHOLE, 20), &around(WHOLE))
                .expect("a place")
                .is_dark()
        );
    }

    #[test]
    fn it_is_beside_the_text_and_not_over_it() {
        let mut page = plain(WHOLE, 255);
        let text = area(560, 120, 800, 492);
        written(&mut page, text, 30);
        let found = find(&page, &around(WHOLE)).expect("a place");
        assert!(found.calm);
        assert_eq!(found.area.within(text), None, "{found:?}");
        // Under it, the nearest to the middle.
        assert!(found.area.y >= 612 && found.area.y < 640, "{found:?}");
    }

    #[test]
    fn it_leaves_the_pointer_and_the_pill_alone() {
        let page = plain(WHOLE, 255);
        let pill = area(860, 420, 200, 36);
        let pointer = Point { x: 960, y: 700 };
        let found = find(
            &page,
            &Around {
                pointer,
                // The last is what is drawn over the whole screen.
                ours: vec![pill, area(0, 0, 1920, 1079)],
                ..around(WHOLE)
            },
        )
        .expect("a place");
        assert!(found.calm);
        assert_eq!(found.area.within(pill), None, "{found:?}");
        assert!(!found.area.has(pointer), "{found:?}");
    }

    #[test]
    fn there_is_room_beside_what_the_pill_shows() {
        let (window, pill) = (area(440, 448, 1040, 620), area(942, 1008, 36, 36));
        let settings = area(20, 20, 300, 400);
        assert_eq!(seen(vec![settings, window]), [settings, window]);
        shows(window, vec![pill]);
        assert_eq!(seen(vec![settings, window]), [settings, pill]);
        let found = |ours| find(&plain(WHOLE, 255), &Around { ours, ..around(WHOLE) }).expect("a place");
        // It would be in its window, and isn't on it.
        let place = found(seen(vec![window])).area;
        assert!(place.within(window).is_some() && place.within(pill).is_none(), "{place:?}");
        // A card that opens upwards is left alone, all of it.
        let card = area(782, 748, 356, 296);
        assert_eq!(found(vec![card]).area.within(card), None);
    }

    #[test]
    fn it_is_in_what_the_user_looks_at() {
        // On another screen than the first, on its left.
        let screen = area(-3440, 200, 3440, 1440);
        let front = area(-1400, 300, 1300, 1200);
        let found = find(
            &plain(screen, 240),
            &Around {
                front: Some(front),
                scale: 1.25,
                ..around(screen)
            },
        )
        .expect("a place");
        assert_eq!(found.area.within(front), Some(found.area), "{found:?}");
        assert!(found.area.width >= 850, "{found:?}");
    }

    #[test]
    fn a_narrower_place_that_is_near_is_better_than_a_far_one() {
        let mut page = plain(WHOLE, 255);
        // Two columns of text with a gap, and nothing at the very bottom.
        written(&mut page, area(0, 0, 640, 700), 30);
        written(&mut page, area(1290, 0, 630, 700), 30);
        let found = find(&page, &around(WHOLE)).expect("a place");
        assert!(found.calm && found.area.width < 700, "{found:?}");
        assert!(found.area.x >= 640 && found.area.x + found.area.width <= 1290);
    }

    #[test]
    fn words_need_a_ground_where_nothing_is_calm() {
        let mut page = plain(WHOLE, 200);
        written(&mut page, WHOLE, 40);
        let found = find(&page, &around(WHOLE)).expect("a place");
        assert!(!found.calm);
        // A line across an empty page is little enough.
        let mut page = plain(WHOLE, 200);
        for x in 0..1920 {
            let at = (486 * 1920 + x) * 4;
            page.bytes[at..at + 4].fill(20);
        }
        assert!(find(&page, &around(WHOLE)).expect("a place").calm);
    }

    #[test]
    fn a_finer_picture_gives_the_same_place() {
        let whole = area(0, 0, 1440, 900);
        let fine = plain(area(0, 0, 2880, 1800), 240);
        let found = find(&fine, &around(whole)).expect("a place");
        let same = find(&plain(whole, 240), &around(whole)).expect("a place");
        assert!(
            (found.area.x - same.area.x).abs() <= 16 && (found.area.y - same.area.y).abs() <= 16
        );
        assert!(found.area.within(whole) == Some(found.area) && found.area.width >= 700);
    }

    #[test]
    fn a_screen_too_small_has_no_place() {
        let small = area(0, 0, 300, 200);
        assert_eq!(find(&plain(small, 0), &around(small)), None);
        assert_eq!(
            find(&plain(area(0, 0, 8, 8), 0), &around(area(0, 0, 8, 8))),
            None
        );
    }

    /// Of a wide screen full of things. `cargo test --release -- --ignored`.
    #[test]
    #[ignore = "it measures time"]
    fn it_takes_a_few_milliseconds() {
        let screen = area(0, 0, 3440, 1440);
        let mut page = plain(screen, 255);
        written(&mut page, area(300, 0, 2400, 1300), 30);
        let mut around = around(screen);
        around.scale = 1.25;
        let mut took: Vec<Duration> = (0..20)
            .map(|_| {
                let start = Instant::now();
                std::hint::black_box(find(&page, &around));
                start.elapsed()
            })
            .collect();
        took.sort();
        println!("found in {:?}, at most {:?}", took[10], took[19]);
        assert!(took[10] < Duration::from_millis(12), "{took:?}");
    }
}
