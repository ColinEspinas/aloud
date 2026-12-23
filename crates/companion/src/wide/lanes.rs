//! The few things a processor does to several numbers at once, in the words
//! of each kind of processor.
//!
//! Left to the compiler, loops over arrays gave the same speed but took it
//! many minutes to build.

pub const WIDEST: usize = 8;

/// Several numbers that are worked on together. Whole ones wrap.
pub trait Lanes: Copy {
    type Whole: Copy;
    /// How many they are, 8 at most.
    const WIDE: usize;

    fn all(one: f32) -> Self;
    /// Of these, the first `WIDE`.
    fn of(them: [f32; WIDEST]) -> Self;
    fn told(self) -> [f32; WIDEST];
    fn add(self, other: Self) -> Self;
    fn sub(self, other: Self) -> Self;
    fn mul(self, other: Self) -> Self;
    fn div(self, other: Self) -> Self;
    fn min(self, other: Self) -> Self;
    fn max(self, other: Self) -> Self;
    fn abs(self) -> Self;
    fn sqrt(self) -> Self;
    /// This times `by`, and `more`.
    fn times_plus(self, by: Self, more: Self) -> Self;
    /// `yes` where this is under `than`, else `no`.
    fn under(self, than: Self, yes: Self, no: Self) -> Self;
    fn any_over(self, than: Self) -> bool;
    /// Without what is after the point.
    fn cut(self) -> Self::Whole;
    fn number(whole: Self::Whole) -> Self;
    fn bits(self) -> Self::Whole;
    fn from_bits(whole: Self::Whole) -> Self;

    fn whole(one: i32) -> Self::Whole;
    fn plus(a: Self::Whole, b: Self::Whole) -> Self::Whole;
    fn times(a: Self::Whole, b: Self::Whole) -> Self::Whole;
    fn and(a: Self::Whole, b: Self::Whole) -> Self::Whole;
    fn xor(a: Self::Whole, b: Self::Whole) -> Self::Whole;
    fn up<const BY: i32>(a: Self::Whole) -> Self::Whole;
    /// Filled with zeros.
    fn down<const BY: i32>(a: Self::Whole) -> Self::Whole;
}

/// What a processor has a word for.
#[cfg(any(target_arch = "x86_64", target_arch = "aarch64"))]
macro_rules! ours {
    ($($name:ident($other:ident) = $what:ident;)*) => {
        $(
            #[inline(always)]
            fn $name(self, $other: Self) -> Self {
                // SAFETY: the processor has it, or this type wouldn't have
                // been chosen.
                unsafe { Self($what(self.0, $other.0)) }
            }
        )*
    };
}

/// The same, for what is made or whole.
#[cfg(any(target_arch = "x86_64", target_arch = "aarch64"))]
macro_rules! says {
    ($($name:ident($($arg:ident: $type:ty),*) -> $out:ty = $what:expr;)*) => {
        $(
            #[inline(always)]
            fn $name($($arg: $type),*) -> $out {
                // SAFETY: as above.
                unsafe { $what }
            }
        )*
    };
}

#[cfg(target_arch = "x86_64")]
pub mod x86 {
    use super::{Lanes, WIDEST};
    use std::arch::x86_64::*;

    /// Eight at once, on almost every PC since 2013. Only to be made where
    /// the processor was found to have AVX2 and FMA: that is what makes all of
    /// this sound.
    #[derive(Clone, Copy)]
    pub struct Avx2(__m256);

    /// Four at once, on all of them.
    #[derive(Clone, Copy)]
    pub struct Sse2(__m128);

    impl Lanes for Avx2 {
        type Whole = __m256i;
        const WIDE: usize = 8;

        says! {
            all(one: f32) -> Self = Self(_mm256_set1_ps(one));
            of(them: [f32; WIDEST]) -> Self = Self(_mm256_loadu_ps(them.as_ptr()));
            whole(one: i32) -> __m256i = _mm256_set1_epi32(one);
            number(whole: __m256i) -> Self = Self(_mm256_cvtepi32_ps(whole));
            from_bits(whole: __m256i) -> Self = Self(_mm256_castsi256_ps(whole));
            plus(a: __m256i, b: __m256i) -> __m256i = _mm256_add_epi32(a, b);
            times(a: __m256i, b: __m256i) -> __m256i = _mm256_mullo_epi32(a, b);
            and(a: __m256i, b: __m256i) -> __m256i = _mm256_and_si256(a, b);
            xor(a: __m256i, b: __m256i) -> __m256i = _mm256_xor_si256(a, b);
        }

        #[inline(always)]
        fn told(self) -> [f32; WIDEST] {
            let mut them = [0.; WIDEST];
            // SAFETY: as above, and there is room for eight.
            unsafe { _mm256_storeu_ps(them.as_mut_ptr(), self.0) };
            them
        }

        ours! {
            add(other) = _mm256_add_ps;
            sub(other) = _mm256_sub_ps;
            mul(other) = _mm256_mul_ps;
            div(other) = _mm256_div_ps;
            min(other) = _mm256_min_ps;
            max(other) = _mm256_max_ps;
        }

        #[inline(always)]
        fn abs(self) -> Self {
            // SAFETY: as above.
            unsafe { Self(_mm256_andnot_ps(_mm256_set1_ps(-0.), self.0)) }
        }

        #[inline(always)]
        fn sqrt(self) -> Self {
            // SAFETY: as above.
            unsafe { Self(_mm256_sqrt_ps(self.0)) }
        }

        #[inline(always)]
        fn times_plus(self, by: Self, more: Self) -> Self {
            // SAFETY: as above.
            unsafe { Self(_mm256_fmadd_ps(self.0, by.0, more.0)) }
        }

        #[inline(always)]
        fn under(self, than: Self, yes: Self, no: Self) -> Self {
            // SAFETY: as above.
            unsafe {
                Self(_mm256_blendv_ps(
                    no.0,
                    yes.0,
                    _mm256_cmp_ps::<_CMP_LT_OQ>(self.0, than.0),
                ))
            }
        }

        #[inline(always)]
        fn any_over(self, than: Self) -> bool {
            // SAFETY: as above.
            unsafe { _mm256_movemask_ps(_mm256_cmp_ps::<_CMP_GT_OQ>(self.0, than.0)) != 0 }
        }

        #[inline(always)]
        fn cut(self) -> __m256i {
            // SAFETY: as above.
            unsafe { _mm256_cvttps_epi32(self.0) }
        }

        #[inline(always)]
        fn bits(self) -> __m256i {
            // SAFETY: as above.
            unsafe { _mm256_castps_si256(self.0) }
        }

        #[inline(always)]
        fn up<const BY: i32>(a: __m256i) -> __m256i {
            // SAFETY: as above.
            unsafe { _mm256_slli_epi32::<BY>(a) }
        }

        #[inline(always)]
        fn down<const BY: i32>(a: __m256i) -> __m256i {
            // SAFETY: as above.
            unsafe { _mm256_srli_epi32::<BY>(a) }
        }
    }

    impl Lanes for Sse2 {
        type Whole = __m128i;
        const WIDE: usize = 4;

        says! {
            all(one: f32) -> Self = Self(_mm_set1_ps(one));
            of(them: [f32; WIDEST]) -> Self = Self(_mm_loadu_ps(them.as_ptr()));
            whole(one: i32) -> __m128i = _mm_set1_epi32(one);
            number(whole: __m128i) -> Self = Self(_mm_cvtepi32_ps(whole));
            from_bits(whole: __m128i) -> Self = Self(_mm_castsi128_ps(whole));
            plus(a: __m128i, b: __m128i) -> __m128i = _mm_add_epi32(a, b);
            and(a: __m128i, b: __m128i) -> __m128i = _mm_and_si128(a, b);
            xor(a: __m128i, b: __m128i) -> __m128i = _mm_xor_si128(a, b);
            // It only knows how to multiply every other one.
            times(a: __m128i, b: __m128i) -> __m128i = {
                let even = _mm_mul_epu32(a, b);
                let odd = _mm_mul_epu32(_mm_srli_si128::<4>(a), _mm_srli_si128::<4>(b));
                _mm_unpacklo_epi32(_mm_shuffle_epi32::<8>(even), _mm_shuffle_epi32::<8>(odd))
            };
        }

        #[inline(always)]
        fn told(self) -> [f32; WIDEST] {
            let mut them = [0.; WIDEST];
            // SAFETY: every such processor has these, and there is room.
            unsafe { _mm_storeu_ps(them.as_mut_ptr(), self.0) };
            them
        }

        ours! {
            add(other) = _mm_add_ps;
            sub(other) = _mm_sub_ps;
            mul(other) = _mm_mul_ps;
            div(other) = _mm_div_ps;
            min(other) = _mm_min_ps;
            max(other) = _mm_max_ps;
        }

        #[inline(always)]
        fn abs(self) -> Self {
            // SAFETY: as above.
            unsafe { Self(_mm_andnot_ps(_mm_set1_ps(-0.), self.0)) }
        }

        #[inline(always)]
        fn sqrt(self) -> Self {
            // SAFETY: as above.
            unsafe { Self(_mm_sqrt_ps(self.0)) }
        }

        #[inline(always)]
        fn times_plus(self, by: Self, more: Self) -> Self {
            self.mul(by).add(more)
        }

        #[inline(always)]
        fn under(self, than: Self, yes: Self, no: Self) -> Self {
            // SAFETY: as above.
            unsafe {
                let is = _mm_cmplt_ps(self.0, than.0);
                Self(_mm_or_ps(_mm_and_ps(is, yes.0), _mm_andnot_ps(is, no.0)))
            }
        }

        #[inline(always)]
        fn any_over(self, than: Self) -> bool {
            // SAFETY: as above.
            unsafe { _mm_movemask_ps(_mm_cmpgt_ps(self.0, than.0)) != 0 }
        }

        #[inline(always)]
        fn cut(self) -> __m128i {
            // SAFETY: as above.
            unsafe { _mm_cvttps_epi32(self.0) }
        }

        #[inline(always)]
        fn bits(self) -> __m128i {
            // SAFETY: as above.
            unsafe { _mm_castps_si128(self.0) }
        }

        #[inline(always)]
        fn up<const BY: i32>(a: __m128i) -> __m128i {
            // SAFETY: as above.
            unsafe { _mm_slli_epi32::<BY>(a) }
        }

        #[inline(always)]
        fn down<const BY: i32>(a: __m128i) -> __m128i {
            // SAFETY: as above.
            unsafe { _mm_srli_epi32::<BY>(a) }
        }
    }
}

#[cfg(target_arch = "aarch64")]
pub mod arm {
    use super::{Lanes, WIDEST};
    use std::arch::aarch64::*;

    /// Four at once, on every Mac with an Apple chip.
    #[derive(Clone, Copy)]
    pub struct Neon(float32x4_t);

    impl Lanes for Neon {
        type Whole = int32x4_t;
        const WIDE: usize = 4;

        says! {
            all(one: f32) -> Self = Self(vdupq_n_f32(one));
            of(them: [f32; WIDEST]) -> Self = Self(vld1q_f32(them.as_ptr()));
            whole(one: i32) -> int32x4_t = vdupq_n_s32(one);
            number(whole: int32x4_t) -> Self = Self(vcvtq_f32_s32(whole));
            from_bits(whole: int32x4_t) -> Self = Self(vreinterpretq_f32_s32(whole));
            plus(a: int32x4_t, b: int32x4_t) -> int32x4_t = vaddq_s32(a, b);
            times(a: int32x4_t, b: int32x4_t) -> int32x4_t = vmulq_s32(a, b);
            and(a: int32x4_t, b: int32x4_t) -> int32x4_t = vandq_s32(a, b);
            xor(a: int32x4_t, b: int32x4_t) -> int32x4_t = veorq_s32(a, b);
        }

        #[inline(always)]
        fn told(self) -> [f32; WIDEST] {
            let mut them = [0.; WIDEST];
            // SAFETY: as above, and there is room.
            unsafe { vst1q_f32(them.as_mut_ptr(), self.0) };
            them
        }

        ours! {
            add(other) = vaddq_f32;
            sub(other) = vsubq_f32;
            mul(other) = vmulq_f32;
            div(other) = vdivq_f32;
            min(other) = vminq_f32;
            max(other) = vmaxq_f32;
        }

        #[inline(always)]
        fn abs(self) -> Self {
            // SAFETY: as above.
            unsafe { Self(vabsq_f32(self.0)) }
        }

        #[inline(always)]
        fn sqrt(self) -> Self {
            // SAFETY: as above.
            unsafe { Self(vsqrtq_f32(self.0)) }
        }

        #[inline(always)]
        fn times_plus(self, by: Self, more: Self) -> Self {
            // SAFETY: as above.
            unsafe { Self(vfmaq_f32(more.0, self.0, by.0)) }
        }

        #[inline(always)]
        fn under(self, than: Self, yes: Self, no: Self) -> Self {
            // SAFETY: as above.
            unsafe { Self(vbslq_f32(vcltq_f32(self.0, than.0), yes.0, no.0)) }
        }

        #[inline(always)]
        fn any_over(self, than: Self) -> bool {
            // SAFETY: as above.
            unsafe { vmaxvq_u32(vcgtq_f32(self.0, than.0)) != 0 }
        }

        #[inline(always)]
        fn cut(self) -> int32x4_t {
            // SAFETY: as above.
            unsafe { vcvtq_s32_f32(self.0) }
        }

        #[inline(always)]
        fn bits(self) -> int32x4_t {
            // SAFETY: as above.
            unsafe { vreinterpretq_s32_f32(self.0) }
        }

        #[inline(always)]
        fn up<const BY: i32>(a: int32x4_t) -> int32x4_t {
            // SAFETY: as above.
            unsafe { vshlq_n_s32::<BY>(a) }
        }

        #[inline(always)]
        fn down<const BY: i32>(a: int32x4_t) -> int32x4_t {
            // SAFETY: as above.
            unsafe { vreinterpretq_s32_u32(vshrq_n_u32::<BY>(vreinterpretq_u32_s32(a))) }
        }
    }
}

/// One at a time: any other processor, and what the others are held to.
#[cfg(any(test, not(any(target_arch = "x86_64", target_arch = "aarch64"))))]
#[derive(Clone, Copy)]
pub struct Lone(f32);

#[cfg(any(test, not(any(target_arch = "x86_64", target_arch = "aarch64"))))]
impl Lanes for Lone {
    type Whole = i32;
    const WIDE: usize = 1;

    fn all(one: f32) -> Self {
        Self(one)
    }

    fn of(them: [f32; WIDEST]) -> Self {
        Self(them[0])
    }

    fn told(self) -> [f32; WIDEST] {
        [self.0; WIDEST]
    }

    fn add(self, other: Self) -> Self {
        Self(self.0 + other.0)
    }

    fn sub(self, other: Self) -> Self {
        Self(self.0 - other.0)
    }

    fn mul(self, other: Self) -> Self {
        Self(self.0 * other.0)
    }

    fn div(self, other: Self) -> Self {
        Self(self.0 / other.0)
    }

    fn min(self, other: Self) -> Self {
        Self(self.0.min(other.0))
    }

    fn max(self, other: Self) -> Self {
        Self(self.0.max(other.0))
    }

    fn abs(self) -> Self {
        Self(self.0.abs())
    }

    fn sqrt(self) -> Self {
        Self(self.0.sqrt())
    }

    fn times_plus(self, by: Self, more: Self) -> Self {
        Self(self.0 * by.0 + more.0)
    }

    fn under(self, than: Self, yes: Self, no: Self) -> Self {
        if self.0 < than.0 { yes } else { no }
    }

    fn any_over(self, than: Self) -> bool {
        self.0 > than.0
    }

    fn cut(self) -> i32 {
        self.0 as i32
    }

    fn number(whole: i32) -> Self {
        Self(whole as f32)
    }

    fn bits(self) -> i32 {
        self.0.to_bits() as i32
    }

    fn from_bits(whole: i32) -> Self {
        Self(f32::from_bits(whole as u32))
    }

    fn whole(one: i32) -> i32 {
        one
    }

    fn plus(a: i32, b: i32) -> i32 {
        a.wrapping_add(b)
    }

    fn times(a: i32, b: i32) -> i32 {
        a.wrapping_mul(b)
    }

    fn and(a: i32, b: i32) -> i32 {
        a & b
    }

    fn xor(a: i32, b: i32) -> i32 {
        a ^ b
    }

    fn up<const BY: i32>(a: i32) -> i32 {
        a << BY
    }

    fn down<const BY: i32>(a: i32) -> i32 {
        ((a as u32) >> BY) as i32
    }
}
