//! Argon2id, version 19 (RFC 9106), with no secret and no associated data.
//!
//! The `argon2` crate refuses a salt under 8 bytes. Go's takes any, and
//! `std::passwords` verifies a stored hash whatever its salt's length is, so
//! this is the algorithm over the `blake2` crate.

use blake2::digest::block_api::{Buffer, UpdateCore, VariableOutputCore};
use blake2::{Blake2b512, Blake2bVarCore, Digest};

/// The block size in 64-bit words.
const WORDS: usize = 128;

/// How many slices a pass over a lane is cut into.
const SLICES: usize = 4;

const VERSION: u32 = 0x13;
const ARGON2ID: u32 = 2;

type Block = [u64; WORDS];

const ZERO: Block = [0; WORDS];

/// `length` bytes derived from `password` and `salt`, or why the parameters
/// cannot derive any.
pub(crate) fn derive(
    password: &[u8],
    salt: &[u8],
    passes: u32,
    memory_kib: u32,
    lanes: u8,
    length: u32,
) -> Result<Vec<u8>, String> {
    if passes < 1 {
        return Err("argon2: number of rounds too small".to_string());
    }
    if lanes < 1 {
        return Err("argon2: parallelism degree too low".to_string());
    }
    let mut hasher = Blake2b512::new();
    for number in [
        u32::from(lanes),
        length,
        memory_kib,
        passes,
        VERSION,
        ARGON2ID,
    ] {
        hasher.update(number.to_le_bytes());
    }
    for text in [password, salt, &[], &[]] {
        hasher.update((text.len() as u32).to_le_bytes());
        hasher.update(text);
    }
    let seed = hasher.finalize();

    let lanes = usize::from(lanes);
    let segment = (memory_kib as usize / (SLICES * lanes)).max(2);
    let mut fill = Fill {
        passes: passes as usize,
        lanes,
        segment,
        lane: segment * SLICES,
        blocks: Vec::new(),
    };
    let blocks = fill.lane * lanes;
    fill.blocks
        .try_reserve_exact(blocks)
        .map_err(|_| "argon2: out of memory".to_string())?;
    fill.blocks.resize(blocks, ZERO);
    for lane in 0..lanes {
        for index in 0..2 {
            let mut bytes = [0u8; WORDS * 8];
            let place = [(index as u32).to_le_bytes(), (lane as u32).to_le_bytes()];
            long_hash(&[&seed, &place[0], &place[1]], &mut bytes)?;
            fill.blocks[lane * fill.lane + index] = words(&bytes);
        }
    }
    for pass in 0..fill.passes {
        for slice in 0..SLICES {
            for lane in 0..lanes {
                fill.fill_segment(pass, slice, lane);
            }
        }
    }

    let mut last = ZERO;
    for lane in fill.blocks.chunks(fill.lane) {
        for (word, other) in last.iter_mut().zip(&lane[fill.lane - 1]) {
            *word ^= other;
        }
    }
    let bytes: Vec<u8> = last.iter().flat_map(|word| word.to_le_bytes()).collect();
    let mut out = vec![0; length as usize];
    long_hash(&[&bytes], &mut out)?;
    Ok(out)
}

fn words(bytes: &[u8]) -> Block {
    let mut block = ZERO;
    for (word, bytes) in block.iter_mut().zip(bytes.as_chunks::<8>().0) {
        *word = bytes
            .iter()
            .rev()
            .fold(0, |word, &byte| word << 8 | u64::from(byte));
    }
    block
}

/// The variable-length hash H' (RFC 9106 section 3.3).
fn long_hash(parts: &[&[u8]], out: &mut [u8]) -> Result<(), String> {
    let length = (out.len() as u32).to_le_bytes();
    let hash = |parts: &[&[u8]], out: &mut [u8]| -> Result<(), String> {
        let mut core = Blake2bVarCore::new(out.len()).map_err(|e| e.to_string())?;
        let mut buffer = Buffer::<Blake2bVarCore>::default();
        for part in parts {
            buffer.digest_blocks(part, |blocks| core.update_blocks(blocks));
        }
        let mut whole = Default::default();
        core.finalize_variable_core(&mut buffer, &mut whole);
        out.copy_from_slice(&whole[..out.len()]);
        Ok(())
    };
    let mut whole: Vec<&[u8]> = vec![&length];
    whole.extend_from_slice(parts);
    if out.is_empty() {
        return Ok(());
    }
    if out.len() <= 64 {
        return hash(&whole, out);
    }
    let mut link = [0u8; 64];
    hash(&whole, &mut link)?;
    let mut rest = out;
    loop {
        let (piece, more) = rest.split_at_mut(32);
        piece.copy_from_slice(&link[..32]);
        rest = more;
        let from = link;
        if rest.len() <= 64 {
            return hash(&[&from], rest);
        }
        hash(&[&from], &mut link)?;
    }
}

struct Fill {
    passes: usize,
    lanes: usize,
    /// How many blocks a slice of a lane has.
    segment: usize,
    /// How many blocks a lane has.
    lane: usize,
    blocks: Vec<Block>,
}

impl Fill {
    fn fill_segment(&mut self, pass: usize, slice: usize, lane: usize) {
        // The first half of the first pass picks its blocks by position, not
        // by what the memory holds.
        let by_position = pass == 0 && slice < SLICES / 2;
        let mut position = ZERO;
        position[..6].copy_from_slice(&[
            pass as u64,
            lane as u64,
            slice as u64,
            self.blocks.len() as u64,
            self.passes as u64,
            u64::from(ARGON2ID),
        ]);
        let mut picks = ZERO;
        let first = if pass == 0 && slice == 0 { 2 } else { 0 };
        for index in first..self.segment {
            if by_position && (index == first || index % WORDS == 0) {
                position[6] += 1;
                picks = compress(&compress(&position, &ZERO), &ZERO);
            }
            let at = lane * self.lane + slice * self.segment + index;
            let before = if slice == 0 && index == 0 {
                at + self.lane - 1
            } else {
                at - 1
            };
            let pick = if by_position {
                picks[index % WORDS]
            } else {
                self.blocks[before][0]
            };
            let from = self.reference(pick, pass, slice, lane, index);
            let new = compress(&self.blocks[before], &self.blocks[from]);
            // The first pass writes over zeros.
            for (word, new) in self.blocks[at].iter_mut().zip(&new) {
                *word ^= new;
            }
        }
    }

    /// The block `pick` refers to (RFC 9106 section 3.4.2).
    fn reference(&self, pick: u64, pass: usize, slice: usize, lane: usize, index: usize) -> usize {
        let from = if pass == 0 && slice == 0 {
            lane
        } else {
            (pick >> 32) as usize % self.lanes
        };
        let (mut area, start) = if pass == 0 {
            (slice * self.segment, 0)
        } else {
            (
                (SLICES - 1) * self.segment,
                (slice + 1) % SLICES * self.segment,
            )
        };
        if from == lane {
            area += index;
        }
        if index == 0 || from == lane {
            area -= 1;
        }
        let low = pick & 0xffff_ffff;
        let back = (((low * low) >> 32) * area as u64) >> 32;
        from * self.lane + (start + area - 1 - back as usize) % self.lane
    }
}

/// The compression function G (RFC 9106 section 3.5).
fn compress(a: &Block, b: &Block) -> Block {
    let mut mixed = ZERO;
    for (word, (a, b)) in mixed.iter_mut().zip(a.iter().zip(b)) {
        *word = a ^ b;
    }
    let before = mixed;
    for row in 0..8 {
        permute(&mut mixed, |i| row * 16 + i);
    }
    for column in 0..8 {
        permute(&mut mixed, |i| i / 2 * 16 + column * 2 + i % 2);
    }
    for (word, before) in mixed.iter_mut().zip(&before) {
        *word ^= before;
    }
    mixed
}

/// The permutation P over the sixteen words `at` names.
#[inline(always)]
fn permute(block: &mut Block, at: impl Fn(usize) -> usize) {
    let mut v = [0u64; 16];
    for (i, word) in v.iter_mut().enumerate() {
        *word = block[at(i)];
    }
    for [a, b, c, d] in [
        [0, 4, 8, 12],
        [1, 5, 9, 13],
        [2, 6, 10, 14],
        [3, 7, 11, 15],
        [0, 5, 10, 15],
        [1, 6, 11, 12],
        [2, 7, 8, 13],
        [3, 4, 9, 14],
    ] {
        for (first, second) in [(32, 24), (16, 63)] {
            v[a] = add(v[a], v[b]);
            v[d] = (v[d] ^ v[a]).rotate_right(first);
            v[c] = add(v[c], v[d]);
            v[b] = (v[b] ^ v[c]).rotate_right(second);
        }
    }
    for (i, word) in v.iter().enumerate() {
        block[at(i)] = *word;
    }
}

/// BLAKE2b's addition with the product of the low halves.
#[inline(always)]
fn add(a: u64, b: u64) -> u64 {
    let product = (a & 0xffff_ffff) * (b & 0xffff_ffff);
    a.wrapping_add(b).wrapping_add(product.wrapping_mul(2))
}
