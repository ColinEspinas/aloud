//! Several numbers worked on at once, and the few functions the ball is
//! drawn with: close enough for colors, and many times faster than the exact
//! ones.

pub mod lanes;

use lanes::{Lanes, WIDEST};
use std::ops::{Add, AddAssign, Div, Mul, Neg, Sub};

#[derive(Clone, Copy)]
pub struct F<L>(pub L);

/// The same, whole.
#[derive(Clone, Copy)]
pub struct I<L: Lanes>(pub L::Whole);

impl<L: Lanes> I<L> {
    #[inline(always)]
    pub fn plus(self, more: i32) -> Self {
        Self(L::plus(self.0, L::whole(more)))
    }
}

/// What can stand for several numbers: they, or one for all.
///
/// All that is done with them is put where it is used, `inline(always)`,
/// and no closure is: only there does the compiler know what the processor
/// was found to have, and elsewhere each addition would be a call.
pub trait All<L> {
    fn all(self) -> F<L>;
}

impl<L: Lanes> All<L> for f32 {
    #[inline(always)]
    fn all(self) -> F<L> {
        F(L::all(self))
    }
}

impl<L> All<L> for F<L> {
    #[inline(always)]
    fn all(self) -> F<L> {
        self
    }
}

/// Colors too.
pub trait Colors<L> {
    fn all(self) -> C<L>;
}

impl<L: Lanes> Colors<L> for Light {
    #[inline(always)]
    fn all(self) -> C<L> {
        C::of(self)
    }
}

impl<L> Colors<L> for C<L> {
    #[inline(always)]
    fn all(self) -> C<L> {
        self
    }
}

macro_rules! both_ways {
    ($($trait:ident $name:ident;)*) => {
        $(
            impl<L: Lanes> $trait for F<L> {
                type Output = Self;
                #[inline(always)]
                fn $name(self, other: Self) -> Self {
                    Self(self.0.$name(other.0))
                }
            }
            impl<L: Lanes> $trait<f32> for F<L> {
                type Output = Self;
                #[inline(always)]
                fn $name(self, other: f32) -> Self {
                    Self(self.0.$name(L::all(other)))
                }
            }
            impl<L: Lanes> $trait<F<L>> for f32 {
                type Output = F<L>;
                #[inline(always)]
                fn $name(self, other: F<L>) -> F<L> {
                    F(L::all(self).$name(other.0))
                }
            }
        )*
    };
}
both_ways! {
    Add add;
    Sub sub;
    Mul mul;
    Div div;
}

impl<L: Lanes> AddAssign for F<L> {
    #[inline(always)]
    fn add_assign(&mut self, other: Self) {
        *self = *self + other;
    }
}

impl<L: Lanes> Neg for F<L> {
    type Output = Self;
    #[inline(always)]
    fn neg(self) -> Self {
        0. - self
    }
}

impl<L: Lanes> F<L> {
    #[inline(always)]
    pub fn min(self, other: impl All<L>) -> Self {
        Self(self.0.min(other.all().0))
    }

    #[inline(always)]
    pub fn max(self, other: impl All<L>) -> Self {
        Self(self.0.max(other.all().0))
    }

    #[inline(always)]
    pub fn clamp(self, low: f32, high: f32) -> Self {
        self.max(low).min(high)
    }

    #[inline(always)]
    pub fn abs(self) -> Self {
        Self(self.0.abs())
    }

    #[inline(always)]
    pub fn sqrt(self) -> Self {
        Self(self.0.sqrt())
    }

    #[inline(always)]
    pub fn times_plus(self, by: impl All<L>, more: impl All<L>) -> Self {
        Self(self.0.times_plus(by.all().0, more.all().0))
    }

    /// `yes` where this is under `than`, else `no`.
    #[inline(always)]
    pub fn under(self, than: impl All<L>, yes: impl All<L>, no: impl All<L>) -> Self {
        Self(self.0.under(than.all().0, yes.all().0, no.all().0))
    }

    #[inline(always)]
    pub fn any_over(self, than: f32) -> bool {
        self.0.any_over(L::all(than))
    }

    /// The whole number under it, as a number and as a whole. Only for what
    /// an `i32` holds.
    #[inline(always)]
    pub fn floor(self) -> (Self, I<L>) {
        let cut = L::number(self.0.cut());
        // Cut, what is under zero went up.
        let down = Self(self.0.under(cut, cut.sub(L::all(1.)), cut));
        (down, I(down.0.cut()))
    }

    #[inline(always)]
    pub fn mix(self, to: impl All<L>, by: impl All<L>) -> Self {
        (to.all() - self).times_plus(by, self)
    }

    /// From 0 at `from` to 1 at `to`, which can be the lower of the two.
    #[inline(always)]
    pub fn step(self, from: f32, to: f32) -> Self {
        let k = ((self - from) * (1. / (to - from))).clamp(0., 1.);
        k * k * k.times_plus(-2., 3.)
    }

    #[inline(always)]
    pub fn sin(self) -> Self {
        use std::f32::consts::{FRAC_1_PI, PI};
        let (turns, I(whole)) = (self * FRAC_1_PI + 0.5).floor();
        let x = self - turns * PI;
        let x2 = x * x;
        let y = x2
            .times_plus(-0.000_183_641, 0.008_306_34)
            .times_plus(x2, -0.166_648_3)
            .times_plus(x2, 0.999_996_6)
            * x;
        // Every other half turn is upside down.
        Self(L::from_bits(L::xor(y.0.bits(), L::up::<31>(whole))))
    }

    #[inline(always)]
    pub fn cos(self) -> Self {
        (self + std::f32::consts::FRAC_PI_2).sin()
    }

    /// Two to the power of it.
    #[inline(always)]
    pub fn exp2(self) -> Self {
        let x = self.clamp(-60., 60.);
        let (down, I(whole)) = x.floor();
        let f = x - down;
        let y = f
            .times_plus(0.078_137_03, 0.226_183_57)
            .times_plus(f, 0.695_554_4)
            .times_plus(f, 1.);
        Self(L::from_bits(L::plus(y.0.bits(), L::up::<23>(whole))))
    }

    #[inline(always)]
    pub fn exp(self) -> Self {
        (self * std::f32::consts::LOG2_E).exp2()
    }

    /// How many times two makes it, of what is over zero.
    #[inline(always)]
    pub fn log2(self) -> Self {
        let bits = self.0.bits();
        let power = Self(L::number(L::down::<23>(bits))) - 127.;
        let rest = L::plus(L::and(bits, L::whole(0x007f_ffff)), L::whole(0x3f80_0000));
        let x = Self(L::from_bits(rest));
        x.times_plus(-0.081_608_26, 0.645_085_1)
            .times_plus(x, -2.120_521_4)
            .times_plus(x, 4.069_916)
            .times_plus(x, power - 2.512_782_8)
    }

    #[inline(always)]
    pub fn ln(self) -> Self {
        self.log2() * std::f32::consts::LN_2
    }

    /// Of what isn't under zero.
    #[inline(always)]
    pub fn pow(self, by: f32) -> Self {
        (self.max(1e-12).log2() * by).exp2()
    }

    /// The value of `table` at this place, between two of its own.
    #[inline(always)]
    pub fn within(self, table: &[f32; 16]) -> Self {
        let mut them = self.clamp(0., 14.99).0.told();
        for x in &mut them[..L::WIDE] {
            let low = *x as usize & 15;
            let (a, b) = (table[low], table[(low + 1) & 15]);
            *x = a + (b - a) * (*x - low as f32);
        }
        Self(L::of(them))
    }

    /// As a screen is told how bright a light is: to the power of 1 / 2.2,
    /// from its roots.
    #[inline(always)]
    fn seen(self) -> Self {
        let x = self.clamp(0., 1.);
        let a = x.sqrt();
        let b = a.sqrt();
        let c = b.sqrt();
        (a * 0.887_483_4 + b * 0.190_346_96 - c * 0.044_624_826 - x * 0.033_449_71).clamp(0., 1.)
    }

    #[inline(always)]
    pub fn told(self) -> [f32; WIDEST] {
        self.0.told()
    }
}

#[inline(always)]
pub fn length<L: Lanes>(x: F<L>, y: F<L>) -> F<L> {
    (x * x + y * y).sqrt()
}

/// The lower of the two, rounded where they meet, over `by`.
#[inline(always)]
pub fn melt<L: Lanes>(a: F<L>, b: F<L>, by: f32) -> F<L> {
    let h = (by - (a - b).abs()).max(0.) * (1. / by);
    a.min(b) - h * h * (by * 0.25)
}

/// Colors as light is mixed, not as screens are told them.
#[derive(Clone, Copy)]
pub struct C<L> {
    pub r: F<L>,
    pub g: F<L>,
    pub b: F<L>,
}

/// The same, one.
pub type Light = [f32; 3];

/// What `0xrrggbb` is as light.
pub const fn light(color: u32) -> Light {
    const fn one(told: u32) -> f32 {
        let x = (told & 255) as f64 / 255.;
        if x == 0. {
            return 0.;
        }
        // To the power of 2.2: its square, times its fifth root, by steps
        // that near it.
        let (mut root, mut at) = (1., 0);
        while at < 40 {
            let fourth = root * root * root * root;
            root -= (fourth * root - x) / (5. * fourth);
            at += 1;
        }
        (x * x * root) as f32
    }
    [one(color >> 16), one(color >> 8), one(color)]
}

impl<L: Lanes> C<L> {
    #[inline(always)]
    pub fn of([r, g, b]: Light) -> Self {
        Self {
            r: r.all(),
            g: g.all(),
            b: b.all(),
        }
    }

    #[inline(always)]
    pub fn mix(self, to: impl Colors<L>, by: impl All<L>) -> Self {
        let (to, by) = (to.all(), by.all());
        Self {
            r: self.r.mix(to.r, by),
            g: self.g.mix(to.g, by),
            b: self.b.mix(to.b, by),
        }
    }

    #[inline(always)]
    pub fn add(self, light: Light, by: impl All<L>) -> Self {
        let by = by.all();
        Self {
            r: self.r + by * light[0],
            g: self.g + by * light[1],
            b: self.b + by * light[2],
        }
    }

    #[inline(always)]
    pub fn times(self, by: impl All<L>) -> Self {
        let by = by.all();
        Self {
            r: self.r * by,
            g: self.g * by,
            b: self.b * by,
        }
    }

    /// `low`, then `middle`, then `high`, as `at` goes from 0 to 1.
    #[inline(always)]
    pub fn ramp(low: Light, middle: Light, high: Light, at: F<L>) -> Self {
        C::of(low)
            .mix(middle, at.step(0., 0.5))
            .mix(high, at.step(0.5, 1.))
    }

    /// As screens are told them.
    #[inline(always)]
    pub fn shown(self) -> Self {
        Self {
            r: self.r.seen(),
            g: self.g.seen(),
            b: self.b.seen(),
        }
    }
}

/// A color and how much of it there is.
pub type Over<L> = (C<L>, F<L>);

/// `a` over `b`.
#[inline(always)]
pub fn over<L: Lanes>(a: Over<L>, b: Over<L>) -> Over<L> {
    let under = b.1 * (1. - a.1);
    let all = a.1 + under;
    let by = under / all.max(1e-5);
    (a.0.mix(b.0, by), all)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn worst<L: Lanes>(
        (from, to): (f32, f32),
        ours: impl Fn(F<L>) -> F<L>,
        exact: impl Fn(f32) -> f32,
    ) -> f32 {
        (0..4000u16)
            .map(|at| from + (to - from) * f32::from(at) / 4000.)
            .map(|x| (ours(x.all()).told()[L::WIDE - 1] - exact(x)).abs())
            .fold(0., f32::max)
    }

    fn are_close<L: Lanes>() {
        assert!(worst::<L>((-40., 40.), F::sin, f32::sin) < 1e-3);
        assert!(worst::<L>((-40., 40.), F::cos, f32::cos) < 1e-3);
        assert!(worst::<L>((-9., 0.5), F::exp, f32::exp) < 1e-3);
        assert!(worst::<L>((0.01, 9.), F::log2, f32::log2) < 1e-3);
        assert!(worst::<L>((0., 1.), |x| x.pow(2.45), |x| x.powf(2.45)) < 1e-3);
        assert!(worst::<L>((-9., 9.), |x| x.floor().0, f32::floor) < 1e-6);
        assert!(
            worst::<L>(
                (-9., 9.),
                |x| x.under(2., 1., x.abs()),
                |x| { if x < 2. { 1. } else { x.abs() } }
            ) == 0.
        );
        let shown = |x: F<L>| C { r: x, g: x, b: x }.shown().g;
        assert!(worst::<L>((0.002, 1.), shown, |x| x.powf(1. / 2.2)) < 1. / 1000.);
        let hash = |x: F<L>| {
            F(L::number(L::down::<9>(L::times(
                x.0.cut(),
                L::whole(0x27d4_eb2d),
            ))))
        };
        let exact = |x: f32| ((x as i32).wrapping_mul(0x27d4_eb2d) as u32 >> 9) as f32;
        assert!(worst::<L>((-900., 900.), hash, exact) == 0.);
    }

    #[test]
    fn the_quick_functions_are_close_to_the_exact_ones() {
        are_close::<lanes::Lone>();
        #[cfg(target_arch = "x86_64")]
        {
            are_close::<lanes::x86::Sse2>();
            if is_x86_feature_detected!("avx2") && is_x86_feature_detected!("fma") {
                are_close::<lanes::x86::Avx2>();
            }
        }
        #[cfg(target_arch = "aarch64")]
        are_close::<lanes::arm::Neon>();
    }
}
