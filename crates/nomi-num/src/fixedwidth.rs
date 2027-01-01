//! std::int's fixed-width operations: modular arithmetic, rotations, zero
//! counts and byte swaps at 32 and 64 bits. Each reads the low bits of its
//! operands, two's complement. A 32-bit answer is unsigned and a 64-bit one
//! is the two's complement `i64`.

use crate::{Fault, Int};

impl Int {
    /// The low 32 bits, two's complement.
    fn low32(&self) -> u32 {
        self.low64() as u32
    }

    /// `Int.wrapping_add`: the sum modulo 2^64.
    pub fn wrapping_add(&self, b: &Int) -> i64 {
        self.low64().wrapping_add(b.low64()) as i64
    }

    /// `Int.wrapping_sub`: the difference modulo 2^64.
    pub fn wrapping_sub(&self, b: &Int) -> i64 {
        self.low64().wrapping_sub(b.low64()) as i64
    }

    /// `Int.wrapping_mul`: the product modulo 2^64.
    pub fn wrapping_mul(&self, b: &Int) -> i64 {
        self.low64().wrapping_mul(b.low64()) as i64
    }

    /// `Int.wrapping_add_32`: the sum modulo 2^32.
    pub fn wrapping_add_32(&self, b: &Int) -> i64 {
        self.low32().wrapping_add(b.low32()).into()
    }

    /// `Int.wrapping_sub_32`: the difference modulo 2^32.
    pub fn wrapping_sub_32(&self, b: &Int) -> i64 {
        self.low32().wrapping_sub(b.low32()).into()
    }

    /// `Int.wrapping_mul_32`: the product modulo 2^32.
    pub fn wrapping_mul_32(&self, b: &Int) -> i64 {
        self.low32().wrapping_mul(b.low32()).into()
    }

    /// `Int.rotate_left_32`: the low 32 bits rotated left by `k` modulo 32.
    /// A negative `k` rotates right.
    pub fn rotate_left_32(&self, k: &Int) -> i64 {
        // 32 divides 2^32, so k's low bits hold its value modulo 32.
        self.low32().rotate_left(k.low32() % 32).into()
    }

    /// `Int.rotate_left_64`: the low 64 bits rotated left by `k` modulo 64.
    /// A negative `k` rotates right.
    pub fn rotate_left_64(&self, k: &Int) -> i64 {
        self.low64().rotate_left(k.low32() % 64) as i64
    }

    /// `Int.leading_zeros_32`.
    pub fn leading_zeros_32(&self) -> i64 {
        self.low32().leading_zeros().into()
    }

    /// `Int.leading_zeros_64`.
    pub fn leading_zeros_64(&self) -> i64 {
        self.low64().leading_zeros().into()
    }

    /// `Int.trailing_zeros_32`.
    pub fn trailing_zeros_32(&self) -> i64 {
        self.low32().trailing_zeros().into()
    }

    /// `Int.trailing_zeros_64`.
    pub fn trailing_zeros_64(&self) -> i64 {
        self.low64().trailing_zeros().into()
    }

    /// `Int.swap_bytes_16`: the low 16 bits with their bytes reversed.
    pub fn swap_bytes_16(&self) -> i64 {
        (self.low64() as u16).swap_bytes().into()
    }

    /// `Int.swap_bytes_32`: the low 32 bits with their bytes reversed.
    pub fn swap_bytes_32(&self) -> i64 {
        self.low32().swap_bytes().into()
    }

    /// `Int.swap_bytes_64`: the low 64 bits with their bytes reversed.
    pub fn swap_bytes_64(&self) -> i64 {
        self.low64().swap_bytes() as i64
    }

    /// `Int.wrap_signed`: the value modulo 2^`width`, in the two's
    /// complement range of `width` bits.
    pub fn wrap_signed(&self, width: &Int) -> Result<Int, Fault> {
        if width.sign() <= 0 {
            return Err(Fault::new(format!(
                "Int.wrap_signed: width {width} is not positive"
            )));
        }
        // A value already in the range is the answer, so the cost is
        // bounded by its size and not by the width.
        if self.bit_length() < width.saturated() {
            return Ok(self.clone());
        }
        let modulus = Int::ONE.shl(width)?;
        let low = self & &(&modulus - &Int::ONE);
        if low.bit_length() == width.saturated() {
            return Ok(&low - &modulus);
        }
        Ok(low)
    }
}
