//! DEFLATE decoding (RFC 1951), as Go's `compress/flate` decodes it.
//!
//! What a program sees of a decoder beyond its output is how many bytes it
//! read, the byte a corrupt stream is refused at, and the size of each piece a
//! stream answers. Those follow from reading a byte only when a code needs
//! one, and from giving the window out when it is full, so this is Go's
//! algorithm rather than a crate's.
//!
//! It reads from an [`Input`] that may not hold the whole stream yet. Each
//! thing read (a block's header, a literal, a length with its distance) is
//! read whole or not at all: when the bytes run out, the position goes back to
//! where that thing starts and [`Stop::Need`] asks for more.

/// How far back a match reaches, and the size of the window.
const WINDOW: usize = 1 << 15;

const END_OF_BLOCK: usize = 256;
const MAX_LITERALS: usize = 286;
const MAX_DISTANCES: usize = 30;
const CODE_LENGTHS: usize = 19;

/// The order a block's header lists the code length code's lengths in.
const CODE_ORDER: [usize; CODE_LENGTHS] = [
    16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
];

/// Why a stream could not be decoded.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Fault {
    /// The bytes ended before the stream did.
    Truncated,
    /// The compressed data is not valid, found when this many bytes were read.
    Corrupt(u64),
    /// A gzip or zlib header is not one.
    Header,
    Checksum,
    /// A zlib stream names another preset dictionary.
    Dictionary,
    /// The source gave nothing too many times in a row.
    NoProgress,
    /// The source failed. Its own error is the caller's.
    Source,
}

/// Why reading stopped.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Stop {
    /// More of the source is needed.
    Need,
    End,
    Fault(Fault),
}

impl From<Fault> for Stop {
    fn from(fault: Fault) -> Stop {
        Stop::Fault(fault)
    }
}

/// The compressed bytes at hand, and how the source ended, once it has.
#[derive(Default)]
pub(crate) struct Input {
    bytes: Vec<u8>,
    pub(crate) at: usize,
    pub(crate) ended: Option<Fault>,
}

impl Input {
    pub(crate) fn feed(&mut self, more: &[u8]) {
        self.bytes.drain(..self.at);
        self.at = 0;
        self.bytes.extend_from_slice(more);
    }

    /// Whether the source ended and every byte of it was read.
    pub(crate) fn is_done(&self) -> bool {
        self.at == self.bytes.len() && self.ended == Some(Fault::Truncated)
    }

    fn none_left(&self) -> Stop {
        self.ended.map_or(Stop::Need, Stop::Fault)
    }

    pub(crate) fn byte(&mut self) -> Result<u8, Stop> {
        let byte = *self.bytes.get(self.at).ok_or_else(|| self.none_left())?;
        self.at += 1;
        Ok(byte)
    }

    pub(crate) fn take<const N: usize>(&mut self) -> Result<[u8; N], Stop> {
        let mut out = [0; N];
        for byte in &mut out {
            *byte = self.byte()?;
        }
        Ok(out)
    }

    /// Up to `most` of the bytes at hand, at least one.
    fn some(&mut self, most: usize) -> Result<&[u8], Stop> {
        if self.at == self.bytes.len() {
            return Err(self.none_left());
        }
        let from = self.at;
        self.at = self.bytes.len().min(from + most);
        Ok(&self.bytes[from..self.at])
    }
}

const CHUNK_BITS: u32 = 9;
const CHUNKS: usize = 1 << CHUNK_BITS;
const COUNT_MASK: u32 = 15;
const VALUE_SHIFT: u32 = 4;

/// A Huffman code as Go keeps it. A code is looked up by its first nine bits,
/// and by its rest in a table of `links` when it is longer. An entry holds a
/// value above its code's length, and 0 is no code.
struct Huffman {
    min: u32,
    chunks: [u32; CHUNKS],
    links: Vec<Vec<u32>>,
    link_mask: u32,
}

impl Huffman {
    /// The code with these lengths, or `None` when they are not a whole code.
    /// One code of one bit is allowed, and so is no code at all.
    fn new(lengths: &[u8]) -> Option<Huffman> {
        let mut code = Huffman {
            min: 0,
            chunks: [0; CHUNKS],
            links: Vec::new(),
            link_mask: 0,
        };
        let mut count = [0u32; 16];
        for &n in lengths.iter().filter(|&&n| n != 0) {
            count[usize::from(n)] += 1;
        }
        let Some(max) = (1..16).rev().find(|&n| count[n] != 0) else {
            return Some(code);
        };
        let min = (1..16).find(|&n| count[n] != 0)?;
        let mut next = [0u32; 17];
        let mut value = 0u32;
        for n in min..=max {
            value <<= 1;
            next[n] = value;
            value += count[n];
        }
        if value != 1 << max && !(value == 1 && max == 1) {
            return None;
        }
        code.min = min as u32;
        if max as u32 > CHUNK_BITS {
            let links = 1usize << (max as u32 - CHUNK_BITS);
            code.link_mask = links as u32 - 1;
            let first = next[CHUNK_BITS as usize + 1] >> 1;
            for j in first..CHUNKS as u32 {
                let at = (j.reverse_bits() >> (32 - CHUNK_BITS)) as usize;
                code.chunks[at] = ((j - first) << VALUE_SHIFT) | (CHUNK_BITS + 1);
                code.links.push(vec![0; links]);
            }
        }
        for (i, &n) in lengths.iter().enumerate().filter(|(_, n)| **n != 0) {
            let bits = u32::from(n);
            let value = next[usize::from(n)];
            next[usize::from(n)] += 1;
            let chunk = ((i as u32) << VALUE_SHIFT) | bits;
            let reverse = (value.reverse_bits() >> (32 - bits)) as usize;
            if bits <= CHUNK_BITS {
                for at in (reverse..CHUNKS).step_by(1 << bits) {
                    code.chunks[at] = chunk;
                }
            } else {
                let link = code.chunks[reverse & (CHUNKS - 1)] >> VALUE_SHIFT;
                let table = &mut code.links[link as usize];
                for at in (reverse >> CHUNK_BITS..table.len()).step_by(1 << (bits - CHUNK_BITS)) {
                    table[at] = chunk;
                }
            }
        }
        Some(code)
    }

    /// The two codes of a block with fixed ones. Its distances are five plain
    /// bits, of which 30 and 31 stand for nothing.
    fn fixed() -> Option<(Huffman, Huffman)> {
        let mut lengths = [8u8; 288];
        lengths[144..256].fill(9);
        lengths[256..280].fill(7);
        Some((Huffman::new(&lengths)?, Huffman::new(&[5; 32])?))
    }
}

/// The bits read and not used yet, and how many bytes were read.
#[derive(Clone, Copy, Default)]
struct Bits {
    held: u32,
    count: u32,
    read: u64,
}

impl Bits {
    fn more(&mut self, input: &mut Input) -> Result<(), Stop> {
        let byte = input.byte()?;
        self.read += 1;
        self.held |= u32::from(byte) << self.count;
        self.count += 8;
        Ok(())
    }

    fn take(&mut self, n: u32, input: &mut Input) -> Result<usize, Stop> {
        while self.count < n {
            self.more(input)?;
        }
        let value = self.held & ((1 << n) - 1);
        self.held >>= n;
        self.count -= n;
        Ok(value as usize)
    }

    fn corrupt(&self) -> Stop {
        Stop::Fault(Fault::Corrupt(self.read))
    }

    fn symbol(&mut self, code: &Huffman, input: &mut Input) -> Result<usize, Stop> {
        // The shortest code's length is a lower bound on this one's, so no
        // byte past the end of the stream is read.
        let mut n = code.min;
        loop {
            while self.count < n {
                self.more(input)?;
            }
            let mut chunk = code.chunks[self.held as usize & (CHUNKS - 1)];
            n = chunk & COUNT_MASK;
            if n > CHUNK_BITS {
                let link = &code.links[(chunk >> VALUE_SHIFT) as usize];
                chunk = link[((self.held >> CHUNK_BITS) & code.link_mask) as usize];
                n = chunk & COUNT_MASK;
            }
            if n <= self.count {
                if n == 0 {
                    return Err(self.corrupt());
                }
                self.held >>= n;
                self.count -= n;
                return Ok((chunk >> VALUE_SHIFT) as usize);
            }
        }
    }
}

/// The last 32 KiB of output, which matches copy from and pieces are cut from.
struct Window {
    bytes: Vec<u8>,
    write: usize,
    read: usize,
    full: bool,
}

impl Window {
    fn new(dictionary: &[u8]) -> Window {
        let kept = &dictionary[dictionary.len().saturating_sub(WINDOW)..];
        let mut bytes = vec![0; WINDOW];
        bytes[..kept.len()].copy_from_slice(kept);
        let full = kept.len() == WINDOW;
        let write = if full { 0 } else { kept.len() };
        Window {
            bytes,
            write,
            read: write,
            full,
        }
    }

    fn history(&self) -> usize {
        if self.full {
            WINDOW
        } else {
            self.write
        }
    }

    fn room(&self) -> usize {
        WINDOW - self.write
    }

    fn push(&mut self, bytes: &[u8]) {
        self.bytes[self.write..self.write + bytes.len()].copy_from_slice(bytes);
        self.write += bytes.len();
    }

    /// Copies as much of a match as there is room for, and answers how much.
    fn copy(&mut self, distance: usize, length: usize) -> usize {
        let count = length.min(self.room());
        let mut from = (self.write + WINDOW - distance) % WINDOW;
        if from + count <= self.write {
            self.bytes.copy_within(from..from + count, self.write);
            self.write += count;
            return count;
        }
        for _ in 0..count {
            self.bytes[self.write] = self.bytes[from];
            self.write += 1;
            from = (from + 1) % WINDOW;
        }
        count
    }

    /// The output not given out yet.
    fn flush(&mut self) -> Vec<u8> {
        let out = self.bytes[self.read..self.write].to_vec();
        self.read = self.write;
        if self.write == WINDOW {
            self.write = 0;
            self.read = 0;
            self.full = true;
        }
        out
    }
}

/// What comes next in the stream.
#[derive(Clone, Copy)]
enum Next {
    Block,
    Symbol,
    /// The rest of a match.
    Match {
        distance: usize,
        length: usize,
    },
    /// The rest of a stored block.
    Stored(usize),
}

enum Symbol {
    Literal(u8),
    Match { distance: usize, length: usize },
    EndOfBlock,
}

pub(crate) struct Inflate {
    bits: Bits,
    window: Window,
    next: Next,
    last_block: bool,
    codes: Option<(Huffman, Huffman)>,
}

/// A piece of output, and why reading stopped with it, if it did.
pub(crate) type Piece = (Vec<u8>, Option<Stop>);

impl Inflate {
    pub(crate) fn new(dictionary: &[u8]) -> Inflate {
        Inflate {
            bits: Bits::default(),
            window: Window::new(dictionary),
            next: Next::Block,
            last_block: false,
            codes: None,
        }
    }

    /// The next piece of output. It is empty only with a stop, and a stop that
    /// is not [`Stop::Need`] is final.
    pub(crate) fn read(&mut self, input: &mut Input) -> Piece {
        loop {
            match self.step(input) {
                Ok(out) if out.is_empty() => {}
                Ok(out) => {
                    let ended = matches!(self.next, Next::Block) && self.last_block;
                    return (out, ended.then_some(Stop::End));
                }
                Err(Stop::Need) => return (Vec::new(), Some(Stop::Need)),
                Err(stop) => return (self.window.flush(), Some(stop)),
            }
        }
    }

    /// Reads one thing, whole or not at all.
    fn step(&mut self, input: &mut Input) -> Result<Vec<u8>, Stop> {
        let (bits, at) = (self.bits, input.at);
        let result = match self.next {
            Next::Block if self.last_block => Err(Stop::End),
            Next::Block => self.block(input),
            Next::Symbol => return self.symbols(input),
            Next::Match { distance, length } => {
                return Ok(self.copy(distance, length).unwrap_or_default());
            }
            Next::Stored(left) => return self.stored(left, input),
        };
        if result == Err(Stop::Need) {
            (self.bits, input.at) = (bits, at);
        }
        result
    }

    fn block(&mut self, input: &mut Input) -> Result<Vec<u8>, Stop> {
        let header = self.bits.take(3, input)?;
        let last = header & 1 == 1;
        match header >> 1 {
            0 => {
                // The rest of the byte is skipped.
                self.bits.held = 0;
                self.bits.count = 0;
                let sizes: [u8; 4] = input.take()?;
                self.bits.read += 4;
                let length = u16::from_le_bytes([sizes[0], sizes[1]]);
                if u16::from_le_bytes([sizes[2], sizes[3]]) != !length {
                    return Err(self.bits.corrupt());
                }
                self.last_block = last;
                if length > 0 {
                    self.next = Next::Stored(usize::from(length));
                    return Ok(Vec::new());
                }
                return Ok(self.window.flush());
            }
            1 => self.codes = Huffman::fixed(),
            2 => self.codes = Some(self.codes(input)?),
            _ => return Err(self.bits.corrupt()),
        }
        self.last_block = last;
        self.next = Next::Symbol;
        Ok(Vec::new())
    }

    /// The codes a block's header describes.
    fn codes(&mut self, input: &mut Input) -> Result<(Huffman, Huffman), Stop> {
        let bits = &mut self.bits;
        while bits.count < 5 + 5 + 4 {
            bits.more(input)?;
        }
        let literals = bits.take(5, input)? + 257;
        if literals > MAX_LITERALS {
            return Err(bits.corrupt());
        }
        let distances = bits.take(5, input)? + 1;
        if distances > MAX_DISTANCES {
            return Err(bits.corrupt());
        }
        let listed = bits.take(4, input)? + 4;
        let mut lengths = [0u8; CODE_LENGTHS];
        for &at in &CODE_ORDER[..listed] {
            lengths[at] = bits.take(3, input)? as u8;
        }
        let code = Huffman::new(&lengths).ok_or_else(|| bits.corrupt())?;

        let total = literals + distances;
        let mut lengths = Vec::with_capacity(total);
        while lengths.len() < total {
            let symbol = bits.symbol(&code, input)?;
            let (value, repeat) = match symbol {
                0..16 => (symbol as u8, 1),
                16 => {
                    let last = *lengths.last().ok_or_else(|| bits.corrupt())?;
                    (last, 3 + bits.take(2, input)?)
                }
                17 => (0, 3 + bits.take(3, input)?),
                _ => (0, 11 + bits.take(7, input)?),
            };
            if lengths.len() + repeat > total {
                return Err(bits.corrupt());
            }
            lengths.resize(lengths.len() + repeat, value);
        }
        let mut literal = Huffman::new(&lengths[..literals]).ok_or_else(|| bits.corrupt())?;
        let distance = Huffman::new(&lengths[literals..]).ok_or_else(|| bits.corrupt())?;
        // Every block ends with this code, so its length is a lower bound on
        // the bits left whatever the next code is.
        literal.min = literal.min.max(u32::from(lengths[END_OF_BLOCK]));
        Ok((literal, distance))
    }

    fn symbols(&mut self, input: &mut Input) -> Result<Vec<u8>, Stop> {
        let Some((literals, distances)) = &self.codes else {
            return Err(self.bits.corrupt());
        };
        loop {
            let (bits, at) = (self.bits, input.at);
            let symbol = symbol(
                &mut self.bits,
                literals,
                distances,
                self.window.history(),
                input,
            );
            if symbol.as_ref().is_err_and(|stop| *stop == Stop::Need) {
                (self.bits, input.at) = (bits, at);
            }
            match symbol? {
                Symbol::Literal(byte) => {
                    self.window.push(&[byte]);
                    if self.window.room() == 0 {
                        return Ok(self.window.flush());
                    }
                }
                Symbol::EndOfBlock => return Ok(self.end_block()),
                Symbol::Match { distance, length } => {
                    let copied = self.window.copy(distance, length);
                    if self.window.room() == 0 || copied < length {
                        self.next = Next::Match {
                            distance,
                            length: length - copied,
                        };
                        return Ok(self.window.flush());
                    }
                }
            }
        }
    }

    /// Goes on with a match, and answers the window when that fills it.
    fn copy(&mut self, distance: usize, length: usize) -> Option<Vec<u8>> {
        let copied = self.window.copy(distance, length);
        if self.window.room() == 0 || copied < length {
            self.next = Next::Match {
                distance,
                length: length - copied,
            };
            return Some(self.window.flush());
        }
        self.next = Next::Symbol;
        None
    }

    fn stored(&mut self, left: usize, input: &mut Input) -> Result<Vec<u8>, Stop> {
        if left == 0 {
            return Ok(self.end_block());
        }
        let some = input.some(left.min(self.window.room()))?;
        let left = left - some.len();
        self.bits.read += some.len() as u64;
        self.window.push(some);
        self.next = Next::Stored(left);
        if self.window.room() == 0 {
            return Ok(self.window.flush());
        }
        if left == 0 {
            return Ok(self.end_block());
        }
        Ok(Vec::new())
    }

    fn end_block(&mut self) -> Vec<u8> {
        self.next = Next::Block;
        if self.last_block {
            self.window.flush()
        } else {
            Vec::new()
        }
    }
}

fn symbol(
    bits: &mut Bits,
    literals: &Huffman,
    distances: &Huffman,
    history: usize,
    input: &mut Input,
) -> Result<Symbol, Stop> {
    let value = bits.symbol(literals, input)?;
    let length = match value {
        0..256 => return Ok(Symbol::Literal(value as u8)),
        END_OF_BLOCK => return Ok(Symbol::EndOfBlock),
        257..265 => value - 254,
        265..285 => {
            let extra = (value - 261) / 4;
            let base = ((value - 261) % 4 + 4) << extra;
            base + 3 + bits.take(extra as u32, input)?
        }
        285 => 258,
        _ => return Err(bits.corrupt()),
    };
    let distance = match bits.symbol(distances, input)? {
        code @ 0..4 => code + 1,
        code @ 4..MAX_DISTANCES => {
            let extra = (code - 2) / 2;
            ((2 + code % 2) << extra) + 1 + bits.take(extra as u32, input)?
        }
        _ => return Err(bits.corrupt()),
    };
    if distance > history {
        return Err(bits.corrupt());
    }
    Ok(Symbol::Match { distance, length })
}
