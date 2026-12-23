//! The ball: a small living thing of light with two eyes, that shows what
//! goes on by how it looks and moves.
//!
//! There is one, whichever window draws it: it goes from one to the other
//! without a break. It is drawn into a small picture for each frame, at the
//! very place it is, between two pixels too: GPUI puts pictures on whole
//! pixels, and a ball that goes slowly would tremble.

pub use companion::Mood;
use companion::{Life, Sheet, draw};
use conversation::settings::Orb as Kind;
use fndn::{ActiveTheme as _, Mode};
use gpui::{App, Bounds, Corners, Pixels, Point, RenderImage, Window, point, px, size};
use std::collections::VecDeque;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Where and how it is drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cast {
    /// Its middle, in the points of the window.
    pub middle: Point<Pixels>,
    /// How wide its body is at rest. Its light goes further.
    pub across: f32,
    /// How fast it goes, in its own widths a second: it stretches that way.
    pub pull: (f32, f32),
    pub opacity: f32,
}

/// One of the things it is made of, and how much of it is seen: chosen
/// anew, it melts from one into the other.
struct Layer {
    life: Life,
    much: f32,
}

/// A picture of it at the present instant.
struct Shown {
    sheet: Sheet,
    opacity: f32,
    share: f32,
    picture: Arc<RenderImage>,
}

pub struct Orb {
    /// The last is what it is made of now.
    layers: Vec<Layer>,
    now: Option<Instant>,
    /// Drawn since it last moved on.
    shown: Vec<Shown>,
    /// Those of the frames before, which may still be on their way to the
    /// screen. GPUI takes back the place of a picture that nobody holds.
    held: VecDeque<Vec<Shown>>,
}

/// How many frames can be on their way at once.
const FRAMES: usize = 3;
/// How long it takes to melt from one matter into another, in seconds.
const MELT: f32 = 0.32;
/// How often it is drawn when it only breathes, and when it sleeps fast: nothing
/// moves by more than a small part of a pixel in between.
const CALM: Duration = Duration::from_millis(33);
const ASLEEP: Duration = Duration::from_millis(50);
/// Not drawn for this long, it was at rest.
const LEFT: Duration = Duration::from_millis(20);
/// The largest radius it is drawn at, in pixels: past it, it is enlarged.
const LARGEST: f32 = 200.;

fn made_of(kind: Kind) -> companion::Kind {
    match kind {
        Kind::Drop => companion::Kind::Drop,
        Kind::Veil => companion::Kind::Veil,
        Kind::Mochi => companion::Kind::Mochi,
        Kind::Nebula => companion::Kind::Nebula,
    }
}

impl Orb {
    pub fn new(kind: Kind) -> Self {
        Self {
            layers: vec![Layer {
                life: Life::new(made_of(kind)),
                much: 1.,
            }],
            now: None,
            shown: Vec::new(),
            held: VecDeque::new(),
        }
    }

    fn life(&self) -> &Life {
        &self.layers[self.layers.len() - 1].life
    }

    fn lives_each(&mut self) -> impl Iterator<Item = &mut Life> {
        self.layers.iter_mut().map(|layer| &mut layer.life)
    }

    pub fn is_made_of(&mut self, kind: Kind) {
        let kind = made_of(kind);
        if self.life().kind() == kind {
            return;
        }
        // Chosen again before it was gone, it goes on from there.
        let layer = match self
            .layers
            .iter()
            .position(|layer| layer.life.kind() == kind)
        {
            Some(at) => self.layers.remove(at),
            None => Layer {
                life: self.life().made_of(kind),
                much: 0.,
            },
        };
        self.layers.push(layer);
        if self.life().is_away() {
            self.layers.drain(..self.layers.len() - 1);
            self.layers[0].much = 1.;
        }
    }

    pub fn feels(&mut self, mood: Mood) {
        self.lives_each().for_each(|life| life.feels(mood));
    }

    /// How loud the user and the voice are now, from 0 to 1.
    pub fn hears(&mut self, user: f32, voice: f32) {
        self.lives_each().for_each(|life| life.hears(user, voice));
    }

    /// Where what it looks at is, from its middle, in its own widths; nothing
    /// for it to look where it likes.
    pub fn looks_at(&mut self, toward: Option<(f32, f32)>) {
        self.lives_each().for_each(|life| life.looks_at(toward));
    }

    /// It was pressed, or gave something out.
    pub fn is_pushed(&mut self) {
        self.lives_each().for_each(Life::is_pushed);
    }

    /// Under reduced motion it neither wanders nor hops.
    pub fn keeps_still(&mut self, still: bool) {
        self.lives_each().for_each(|life| life.keeps_still(still));
    }

    /// Lives until `now` if it was left as it is for more than a frame: what
    /// it is told next begins now, and not with its last picture.
    pub fn wakes(&mut self, now: Instant) {
        if self.now.is_some_and(|last| now.saturating_duration_since(last) > LEFT) {
            self.lives(now);
        }
    }

    /// Lives until `now`. Asked twice for the same instant, by two windows,
    /// it is the same.
    pub fn lives(&mut self, now: Instant) {
        let last = *self.now.get_or_insert(now);
        let passed = now.saturating_duration_since(last).as_secs_f32();
        if passed == 0. {
            return;
        }
        self.now = Some(now);
        self.lives_each().for_each(|life| life.lives(passed));
        if let [others @ .., last] = &mut self.layers[..] {
            // Told by how far it is, a slow frame doesn't skip the melting.
            let step = passed.min(0.05) / MELT;
            for other in others {
                other.much = (other.much - step).max(0.);
            }
            last.much = (last.much + step).min(1.);
        }
        if self.layers.last().is_some_and(|layer| layer.much >= 1.) {
            self.layers.retain(|layer| layer.much > 0.);
        }
        self.held.push_back(std::mem::take(&mut self.shown));
        if self.held.len() > FRAMES {
            self.held.pop_front();
        }
    }

    /// How long until it is to be drawn again, once it lived until now:
    /// nothing when it is at once, with the next frame of the screen, and
    /// `None` when it isn't there to be drawn. What it is told, or a sound,
    /// changes it: it is to be asked again then.
    pub fn rests(&self) -> Option<Duration> {
        let life = self.life();
        if life.is_away() {
            None
        } else if self.layers.len() > 1 || !life.is_calm() {
            Some(Duration::ZERO)
        } else {
            let calm = if life.mood() == Mood::Sleeps && !life.stirs() {
                ASLEEP
            } else {
                CALM
            };
            Some(calm.min(Duration::from_secs_f32(life.stays_calm())))
        }
    }

    /// Draws it, while a window is painted.
    pub fn paint(&mut self, cast: Cast, window: &mut Window, cx: &mut App) {
        self.paint_share(cast, 1., window, cx);
    }

    /// Draws its share of it, when another window draws the rest over or
    /// under it: together, they look as one that draws it all.
    pub fn paint_share(&mut self, cast: Cast, share: f32, window: &mut Window, cx: &mut App) {
        if cast.across <= 0. || cast.opacity <= 0. || share <= 0. || self.life().is_away() {
            return;
        }
        self.lives_each().for_each(|life| life.is_pulled(cast.pull));
        let scale = window.scale_factor();
        let radius = cast.across / 2. * scale;
        let by = (radius / LARGEST).max(1.);
        let middle = (
            f32::from(cast.middle.x) * scale / by,
            f32::from(cast.middle.y) * scale / by,
        );
        let small = 1. - smooth((cast.across - 40.) / 56.);
        let (left, top, sheet) =
            self.sheet(middle, radius / by, small, cx.theme().mode() == Mode::Dark);
        let picture = self.picture(sheet, cast.opacity.min(1.), share.min(1.));
        let to = |at: f32| px(at * by / scale);
        let place = Bounds::new(
            point(to(left), to(top)),
            size(to(sheet.wide as f32), to(sheet.high as f32)),
        );
        if let Err(error) = window.paint_image(place, place, Corners::default(), picture, 0, false)
        {
            log::warn!("the ball isn't drawn: {error:#}");
        }
    }

    /// The whole pixels that hold it, and where it is on them.
    fn sheet(&self, middle: (f32, f32), radius: f32, small: f32, dark: bool) -> (f32, f32, Sheet) {
        let mut edges = [f32::MAX, f32::MIN, f32::MAX, f32::MIN];
        for layer in &self.layers {
            let [left, right, low, high] = layer.life.reach();
            edges = [
                edges[0].min(left),
                edges[1].max(right),
                edges[2].min(low),
                edges[3].max(high),
            ];
        }
        let left = (middle.0 + edges[0] * radius).floor();
        let right = (middle.0 + edges[1] * radius).ceil();
        let top = (middle.1 - edges[3] * radius).floor();
        let bottom = (middle.1 - edges[2] * radius).ceil();
        let sheet = Sheet {
            wide: (right - left).max(1.) as usize,
            high: (bottom - top).max(1.) as usize,
            x: middle.0 - left,
            y: middle.1 - top,
            radius,
            small,
            dark,
        };
        (left, top, sheet)
    }

    fn picture(&mut self, sheet: Sheet, opacity: f32, share: f32) -> Arc<RenderImage> {
        let same = |shown: &&Shown| {
            shown.sheet == sheet && shown.opacity == opacity && shown.share == share
        };
        if let Some(shown) = self.shown.iter().find(same) {
            return shown.picture.clone();
        }
        let mut bytes = self.drawn(&sheet, opacity);
        if share < 1. {
            keep(share, &mut bytes);
        }
        let (wide, high) = (sheet.wide as u32, sheet.high as u32);
        let frame = image::RgbaImage::from_raw(wide, high, bytes).unwrap_or_default();
        let picture = Arc::new(RenderImage::new(vec![image::Frame::new(frame)]));
        self.shown.push(Shown {
            sheet,
            opacity,
            share,
            picture: picture.clone(),
        });
        picture
    }

    /// Its pixels: blue, green, red, and how much of them there is.
    fn drawn(&self, sheet: &Sheet, opacity: f32) -> Vec<u8> {
        let all: f32 = self.layers.iter().map(|layer| smooth(layer.much)).sum();
        let mut out = vec![0; sheet.wide * sheet.high * 4];
        if let [Layer { life, .. }] = &self.layers[..] {
            draw(
                life.kind(),
                &life.pose(sheet.small),
                sheet,
                opacity,
                &mut out,
            );
            return out;
        }
        let mut one = out.clone();
        let mut sums = vec![[0.; 4]; sheet.wide * sheet.high];
        for Layer { life, much } in &self.layers {
            let much = smooth(*much) / all.max(1e-6);
            draw(
                life.kind(),
                &life.pose(sheet.small),
                sheet,
                opacity,
                &mut one,
            );
            for (sum, pixel) in sums.iter_mut().zip(one.as_chunks::<4>().0) {
                let alpha = f32::from(pixel[3]) * much;
                for color in 0..3 {
                    sum[color] += f32::from(pixel[color]) * alpha;
                }
                sum[3] += alpha;
            }
        }
        for (sum, pixel) in sums.iter().zip(out.as_chunks_mut::<4>().0) {
            if sum[3] > 0. {
                for color in 0..3 {
                    pixel[color] = (sum[color] / sum[3] + 0.5) as u8;
                }
                pixel[3] = (sum[3] + 0.5) as u8;
            }
        }
        out
    }
}

/// Leaves of each pixel what makes it whole again under or over the rest: what
/// can't be seen through stays so on both sides.
fn keep(share: f32, bytes: &mut [u8]) {
    let kept: [u8; 256] = std::array::from_fn(|alpha| {
        let through = 1. - alpha as f32 / 255.;
        ((1. - through.powf(share)) * 255. + 0.5) as u8
    });
    for pixel in bytes.as_chunks_mut::<4>().0 {
        pixel[3] = kept[usize::from(pixel[3])];
    }
}

fn smooth(at: f32) -> f32 {
    let k = at.clamp(0., 1.);
    k * k * (3. - 2. * k)
}

#[cfg(test)]
mod pictures {
    use super::*;

    const FRAME: Duration = Duration::from_micros(6061);

    fn sheet(orb: &Orb, x: f32) -> Sheet {
        orb.sheet((x, 60.), 17.5, 1., true).2
    }

    /// The mean of what changed, from 0 to 1, as it is seen.
    fn far(before: &[u8], after: &[u8]) -> f32 {
        let seen = |pixel: &[u8; 4], color: usize| {
            f32::from(pixel[color]) * f32::from(pixel[3]) / 255. / 255.
        };
        let pixels = before
            .as_chunks::<4>()
            .0
            .iter()
            .zip(after.as_chunks::<4>().0);
        let far = pixels.map(|(a, b)| {
            let far = |color| (seen(a, color) - seen(b, color)).abs();
            (far(0) + far(1) + far(2)) / 3.
        });
        far.sum::<f32>() / (before.len() / 4) as f32
    }

    /// The most a pixel changed.
    fn furthest(before: &[u8], after: &[u8]) -> f32 {
        let pixels = before
            .as_chunks::<4>()
            .0
            .iter()
            .zip(after.as_chunks::<4>().0);
        let far = pixels.map(|(a, b)| {
            let seen = |pixel: &[u8; 4]| f32::from(pixel[1]) * f32::from(pixel[3]) / 255. / 255.;
            (seen(a) - seen(b)).abs()
        });
        far.fold(0., f32::max)
    }

    /// Told to be made of something else at any moment, on its way from one
    /// to another too, it melts: no picture is far from the one before.
    #[test]
    fn it_melts_from_one_matter_into_another() {
        let kinds = [
            Kind::Veil,
            Kind::Mochi,
            Kind::Drop,
            Kind::Nebula,
            Kind::Drop,
            Kind::Mochi,
        ];
        let mut orb = Orb::new(Kind::Drop);
        orb.feels(Mood::Waits);
        let mut now = Instant::now();
        let all = Sheet {
            wide: 80,
            high: 80,
            x: 40.,
            y: 40.,
            radius: 17.5,
            small: 1.,
            dark: true,
        };
        let mut before = None;
        for frame in 0..600 {
            now += FRAME;
            orb.lives(now);
            // Every tenth of a second at first, then as each has melted.
            let turn = match frame {
                300..400 if frame % 16 == 0 => Some(frame / 16),
                400.. if frame % 60 == 0 => Some(frame / 60),
                _ => None,
            };
            if let Some(turn) = turn {
                orb.is_made_of(kinds[turn % kinds.len()]);
            }
            let after = orb.drawn(&all, 1.);
            if let Some(before) = before.replace(after.clone()).filter(|_| frame > 200) {
                let far = far(&before, &after);
                // It all changes within 53 frames, twice as fast midway.
                assert!(far < 0.03, "{far} at frame {frame}");
            }
            assert!(orb.layers.len() <= 4);
        }
        assert_eq!(orb.layers.len(), 1);
    }

    /// Two windows that show it at once show the same.
    #[test]
    fn an_instant_has_one_picture() {
        let mut orb = Orb::new(Kind::Drop);
        orb.feels(Mood::Waits);
        let now = Instant::now();
        orb.lives(now);
        orb.lives(now + FRAME * 20);
        let sheet = sheet(&orb, 40.25);
        let one = orb.picture(sheet, 1., 1.);
        orb.lives(now + FRAME * 20);
        assert!(Arc::ptr_eq(&one, &orb.picture(sheet, 1., 1.)));
        orb.lives(now + FRAME * 21);
        assert!(!Arc::ptr_eq(&one, &orb.picture(sheet, 1., 1.)));
    }

    /// GPUI takes a picture back once nobody holds it: it is held for as
    /// long as a frame that shows it may be on its way, and no longer.
    #[test]
    fn a_picture_is_let_go_a_few_frames_later() {
        let mut orb = Orb::new(Kind::Drop);
        orb.feels(Mood::Waits);
        let mut now = Instant::now();
        let mut drawn = VecDeque::new();
        for frame in 0..100 {
            now += FRAME;
            orb.lives(now);
            let sheet = sheet(&orb, 40. + frame as f32 * 0.1);
            drawn.push_back(Arc::downgrade(&orb.picture(sheet, 1., 1.)));
            let alive = drawn
                .iter()
                .filter(|picture| picture.strong_count() > 0)
                .count();
            assert!(
                alive == drawn.len().min(FRAMES + 1),
                "{alive} at frame {frame}"
            );
            if drawn.len() > FRAMES + 1 {
                drawn.pop_front();
            }
        }
    }

    /// Between two pixels, it is drawn there: its middle goes as smoothly as
    /// it does.
    #[test]
    fn it_is_drawn_between_two_pixels() {
        let mut orb = Orb::new(Kind::Mochi);
        orb.feels(Mood::Waits);
        let mut now = Instant::now();
        for _ in 0..300 {
            now += FRAME;
            orb.lives(now);
        }
        let mut middles = Vec::new();
        for step in 0..40 {
            let x = 60. + step as f32 * 0.05;
            let (left, _, sheet) = orb.sheet((x, 60.), 17.5, 1., true);
            let bytes = orb.drawn(&sheet, 1.);
            let (mut all, mut sum) = (0., 0.);
            for (at, pixel) in bytes.as_chunks::<4>().0.iter().enumerate() {
                let much = f32::from(pixel[3]);
                all += much;
                sum += much * (left + (at % sheet.wide) as f32 + 0.5);
            }
            middles.push(sum / all);
        }
        for pair in middles.windows(2) {
            assert!((pair[1] - pair[0] - 0.05).abs() < 0.015, "{pair:?}");
        }
    }

    /// Drawn as seldom as it says, it moves as little between two pictures as
    /// it does between two frames when it goes slowly.
    #[test]
    fn it_rests_only_while_nothing_moves() {
        for kind in [Kind::Drop, Kind::Veil, Kind::Mochi, Kind::Nebula] {
            for mood in [Mood::Waits, Mood::Listens, Mood::Sleeps] {
                let mut orb = Orb::new(kind);
                orb.feels(mood);
                let start = Instant::now();
                let mut now = start;
                orb.lives(now);
                let all = Sheet {
                    wide: 64,
                    high: 64,
                    x: 32.,
                    y: 32.,
                    radius: 17.5,
                    small: 1.,
                    dark: true,
                };
                let mut before = orb.drawn(&all, 1.);
                let (mut worst, mut frames) = (0f32, 0);
                while now < start + Duration::from_secs(40) {
                    let rests = orb.rests().unwrap_or_default();
                    now += rests.max(FRAME);
                    orb.lives(now);
                    let after = orb.drawn(&all, 1.);
                    if rests > FRAME {
                        worst = worst.max(furthest(&before, &after));
                    }
                    before = after;
                    frames += 1;
                }
                println!(
                    "{kind:?}, {mood:?}: {worst}, {} frames a second",
                    frames / 40
                );
                // An edge that goes a seventh of a pixel.
                assert!(worst < 0.15, "{kind:?}, {mood:?}: {worst}");
                // It looks around at first, then less and less.
                let most = if mood == Mood::Sleeps { 50 } else { 130 };
                assert!(frames / 40 < most, "{kind:?}, {mood:?}: {frames} frames");
                if mood != Mood::Sleeps {
                    continue;
                }
                // Quiet for long, it sleeps fast.
                let (fast, mut frames) = (now, 0);
                while now < fast + Duration::from_secs(120) {
                    now += orb.rests().unwrap_or_default().max(FRAME);
                    orb.lives(now);
                    frames += 1;
                }
                println!("{kind:?}, fast asleep: {} frames a second", frames / 120);
                assert!(frames / 120 < 32, "{kind:?}, fast asleep: {frames} frames");
            }
        }
    }

    /// With the pointer still beside it, it rests as well. Its eyes are on
    /// their way as soon as that one moves, and the first picture after a
    /// rest is no further from the one before than those that follow.
    #[test]
    fn its_eyes_turn_at_once_after_a_rest() {
        let all = Sheet { wide: 64, high: 64, x: 32., y: 32., radius: 17.5, small: 1., dark: true };
        for kind in [Kind::Drop, Kind::Veil, Kind::Mochi, Kind::Nebula] {
            let mut orb = Orb::new(kind);
            orb.feels(Mood::Waits);
            let mut now = Instant::now();
            orb.lives(now);
            let places = [(3., 4.), (-5., 2.), (0.5, -6.), (12., 0.)];
            let (mut first, mut next, mut frames, mut long) = (0f32, 0f32, 0, 0.);
            for turn in 0..24 {
                // The pointer moves at the end of its rest.
                now += CALM;
                orb.wakes(now);
                orb.looks_at(Some(places[turn % places.len()]));
                assert_eq!(orb.rests(), Some(Duration::ZERO), "{kind:?} has seen it move");
                let mut before = orb.drawn(&all, 1.);
                for frame in 0..30 {
                    now += FRAME;
                    orb.lives(now);
                    let after = orb.drawn(&all, 1.);
                    let far = furthest(&before, &after);
                    if frame == 0 { first = first.max(far) } else { next = next.max(far) }
                    before = after;
                }
                // It is still for a while: so are they, but for a blink.
                let still = now;
                while now < still + Duration::from_secs(4) || orb.rests() < Some(CALM) {
                    now += orb.rests().unwrap_or_default().max(FRAME);
                    orb.lives(now);
                    frames += 1;
                    assert!(now < still + Duration::from_secs(30), "{kind:?} never rests");
                }
                long += (now - still).as_secs_f32();
            }
            let rate = frames as f32 / long;
            println!("{kind:?}: {first} after a rest, {next} then; {rate} frames a second while still");
            assert!(first <= next.max(0.15), "{kind:?}: {first}, and {next} then");
        }
    }

    #[test]
    fn gone_it_needs_no_frame() {
        let mut orb = Orb::new(Kind::Veil);
        assert_eq!(orb.rests(), None);
        orb.feels(Mood::Waits);
        assert_eq!(orb.rests(), Some(Duration::ZERO));
        let mut now = Instant::now();
        orb.lives(now);
        orb.feels(Mood::Away);
        for _ in 0..400 {
            now += FRAME;
            orb.lives(now);
        }
        assert_eq!(orb.rests(), None);
        orb.feels(Mood::Sleeps);
        for _ in 0..800 {
            now += FRAME;
            orb.lives(now);
        }
        assert!(orb.rests() >= Some(CALM));
    }

    /// The light of both, one over the other, is that of one, wherever they
    /// are in handing it over.
    #[test]
    fn two_shares_make_one_ball() {
        let mut orb = Orb::new(Kind::Drop);
        orb.feels(Mood::Works);
        let start = Instant::now();
        (0..400).for_each(|frame| orb.lives(start + Duration::from_millis(6 * frame)));
        let sheet = orb.sheet((60., 60.), 17.5, 1., true).2;
        let whole = orb.drawn(&sheet, 1.);
        assert!(whole.as_chunks::<4>().0.iter().any(|pixel| (10..200).contains(&pixel[3])));
        for share in [0.1, 0.35, 0.5, 0.8] {
            let (mut under, mut over) = (whole.clone(), whole.clone());
            keep(share, &mut under);
            keep(1. - share, &mut over);
            for ((one, under), over) in whole.iter().zip(&under).zip(&over).skip(3).step_by(4) {
                let through = |alpha: &u8| 1. - f32::from(*alpha) / 255.;
                let both = (1. - through(under) * through(over)) * 255.;
                assert!((both - f32::from(*one)).abs() < 1.6, "{share}: {one} is {both}");
            }
        }
    }

    #[test]
    #[ignore = "it measures time"]
    fn a_frame_of_it_takes_a_part_of_a_millisecond() {
        let start = Instant::now();
        for kind in [Kind::Drop, Kind::Veil, Kind::Mochi, Kind::Nebula] {
            for scale in [1.25, 2.] {
                let mut orb = Orb::new(kind);
                orb.feels(Mood::Speaks);
                orb.lives(start);
                orb.lives(start + Duration::from_secs(3));
                let radius = 17. * scale;
                let (_, _, sheet) = orb.sheet((100., 100.), radius, 1., false);
                let since = Instant::now();
                for _ in 0..100 {
                    assert!(!orb.drawn(&sheet, 1.).is_empty());
                }
                println!("{kind:?} at {scale}: {:?}", since.elapsed() / 100);
            }
        }
    }
}
