//! Four by four texels in 16 bytes, as every graphics card reads them: BC7 for colours, by its modes 1 and 6 for
//! what is solid and 5 and 6 for what has holes, and BC5 for two numbers that go their own ways, as a relief's.

use rapier3d::glamx::{Vec3, Vec4};

/// Which half each texel is in, for the 64 ways to halve a block: a bit a texel, the first lowest.
#[rustfmt::skip]
const HALVES: [u16; 64] = [
    0xcccc, 0x8888, 0xeeee, 0xecc8, 0xc880, 0xfeec, 0xfec8, 0xec80, 0xc800, 0xffec, 0xfe80, 0xe800, 0xffe8, 0xff00, 0xfff0, 0xf000,
    0xf710, 0x008e, 0x7100, 0x08ce, 0x008c, 0x7310, 0x3100, 0x8cce, 0x088c, 0x3110, 0x6666, 0x366c, 0x17e8, 0x0ff0, 0x718e, 0x399c,
    0xaaaa, 0xf0f0, 0x5a5a, 0x33cc, 0x3c3c, 0x55aa, 0x9696, 0xa55a, 0x73ce, 0x13c8, 0x324c, 0x3bdc, 0x6996, 0xc33c, 0x9966, 0x0660,
    0x0272, 0x04e4, 0x4e40, 0x2720, 0xc936, 0x936c, 0x39c6, 0x639c, 0x9336, 0x9cc6, 0x817e, 0xe718, 0xccf0, 0x0fcc, 0x7744, 0xee22,
];
/// The texel of the second half whose number is a bit shorter; the first half's is always texel 0.
#[rustfmt::skip]
const SHORT: [usize; 64] = [
    15, 15, 15, 15, 15, 15, 15, 15, 15, 15, 15, 15, 15, 15, 15, 15, 15,  2,  8,  2,  2,  8,  8, 15,  2,  8,  2,  2,  8,  8,  2,  2,
    15, 15,  6,  8,  2,  8, 15, 15,  2,  8,  2,  2,  2, 15, 15,  6,  6,  2,  6,  8, 15, 15,  2,  2, 15, 15, 15, 15, 15,  2,  2, 15,
];
/// How far along its line each number stands, of 64.
const QUARTERS: [u32; 4] = [0, 21, 43, 64];
const EIGHTHS: [u32; 8] = [0, 9, 18, 27, 37, 46, 55, 64];
const SIXTEENTHS: [u32; 16] = [0, 4, 9, 13, 17, 21, 26, 30, 34, 38, 43, 47, 51, 55, 60, 64];

pub(super) type Block = [[u8; 4]; 16];

/// How the ends of a line are told: the bits of each channel, and the last one, which all channels of an end
/// share, or all of both ends.
#[derive(Clone, Copy)]
struct Told {
    bits: u32,
    last: Last,
    along: &'static [u32],
}

#[derive(Clone, Copy, PartialEq)]
enum Last {
    None,
    Each,
    Both,
}

const MODE_1: Told = Told { bits: 6, last: Last::Both, along: &EIGHTHS };
const MODE_5: Told = Told { bits: 7, last: Last::None, along: &QUARTERS };
const MODE_5_HOLES: Told = Told { bits: 8, last: Last::None, along: &QUARTERS };
const MODE_6: Told = Told { bits: 7, last: Last::Each, along: &SIXTEENTHS };

/// Some texels as places along a line through their colours.
#[derive(Clone, Copy)]
struct Line {
    /// Its ends as they are written, but for the last bits.
    ends: [[u32; 4]; 2],
    last: [u32; 2],
    at: [u8; 16],
    /// The squares of how far each texel is off, summed.
    off: f32,
}

struct Bits(u128, u32);

impl Bits {
    fn put(&mut self, value: u32, bits: u32) {
        self.0 |= (value as u128) << self.1;
        self.1 += bits;
    }
}

/// The bit in the place of what is told that comes nearest to `v` (0 to 255) with this last bit, and what it reads as.
fn told(v: f32, how: Told, last: u32) -> (u32, f32) {
    let all = how.bits + (how.last != Last::None) as u32;
    let most = ((1u32 << all) - 1) as f32;
    let full = if how.last == Last::None {
        (v * most / 255.0 + 0.5) as u32
    } else {
        2 * ((((v * most / 255.0 - last as f32) * 0.5 + 0.5).max(0.0) as u32).min((1 << how.bits) - 1)) + last
    };
    let read = full << (8 - all) | full >> (2 * all - 8);
    (if how.last == Last::None { full } else { full >> 1 }, read as f32)
}

/// The way in which these differ the most.
fn way(texels: &[Vec4], middle: Vec4) -> Vec4 {
    let mut rows = [Vec4::ZERO; 4];
    for &t in texels {
        let d = t - middle;
        for (k, row) in rows.iter_mut().enumerate() {
            *row += d * d[k];
        }
    }
    let most = (0..4).max_by(|&a, &b| rows[a][a].total_cmp(&rows[b][b])).expect("four");
    let mut way = rows[most];
    for _ in 0..6 {
        let next = Vec4::new(rows[0].dot(way), rows[1].dot(way), rows[2].dot(way), rows[3].dot(way));
        let size = next.abs().max_element();
        if size < 1e-9 {
            break;
        }
        way = next / size;
    }
    way.normalize_or_zero()
}

/// The best line found for these texels. A channel that is not told is nothing in all of them.
fn fit(texels: &[Vec4], how: Told) -> Line {
    let middle = texels.iter().sum::<Vec4>() / texels.len() as f32;
    let along = way(texels, middle);
    let (low, high) = texels.iter().map(|&t| (t - middle).dot(along)).fold((0.0f32, 0.0f32), |(l, h), d| (l.min(d), h.max(d)));
    let mut want = [middle + along * low, middle + along * high];
    let mut best = Line { ends: [[0; 4]; 2], last: [0; 2], at: [0; 16], off: f32::MAX };
    let most = how.along.len() - 1;
    for _ in 0..4 {
        let want_now = want.map(|w| w.clamp(Vec4::ZERO, Vec4::splat(255.0)));
        let line = place(texels, want_now, how);
        if line.off >= best.off {
            break;
        }
        best = line;
        if best.off <= 0.0 {
            break;
        }
        // the ends that would suit those places best
        let (mut aa, mut ab, mut bb, mut a, mut b) = (0.0f32, 0.0f32, 0.0f32, Vec4::ZERO, Vec4::ZERO);
        for (&t, &i) in texels.iter().zip(&best.at) {
            let w = how.along[(i as usize).min(most)] as f32 / 64.0;
            let v = 1.0 - w;
            aa += v * v;
            ab += v * w;
            bb += w * w;
            a += t * v;
            b += t * w;
        }
        let whole = aa * bb - ab * ab;
        if whole.abs() < 1e-4 {
            break;
        }
        want = [(a * bb - b * ab) / whole, (b * aa - a * ab) / whole];
    }
    best
}

/// The line between these ends as it can be told, and each texel put in its place on it.
fn place(texels: &[Vec4], want: [Vec4; 2], how: Told) -> Line {
    let end = |want: Vec4, last: u32| {
        let (mut told_as, mut read) = ([0; 4], Vec4::ZERO);
        for k in 0..4 {
            (told_as[k], read[k]) = told(want[k], how, last);
        }
        (told_as, read, (read - want).length_squared())
    };
    let ((a, b), last) = match how.last {
        Last::None => ((end(want[0], 0), end(want[1], 0)), [0; 2]),
        Last::Each => {
            let nearer = |w| if end(w, 1).2 <= end(w, 0).2 { 1 } else { 0 };
            let last = [nearer(want[0]), nearer(want[1])];
            ((end(want[0], last[0]), end(want[1], last[1])), last)
        }
        Last::Both => {
            let [zero, one] = [0, 1].map(|l| (end(want[0], l), end(want[1], l)));
            if one.0.2 + one.1.2 <= zero.0.2 + zero.1.2 { (one, [1; 2]) } else { (zero, [0; 2]) }
        }
    };
    let between = b.1 - a.1;
    let long = between.length_squared();
    let most = how.along.len() - 1;
    let mut line = Line { ends: [a.0, b.0], last, at: [0; 16], off: 0.0 };
    for (&t, at) in texels.iter().zip(&mut line.at) {
        let far = if long > 0.0 { ((t - a.1).dot(between) / long).clamp(0.0, 1.0) } else { 0.0 };
        let near = (far * most as f32 + 0.5) as usize;
        // as the card reads it, which rounds to whole numbers
        let off = |i: usize| {
            let w = how.along[i] as f32;
            let read = ((a.1 * (64.0 - w) + b.1 * w + 32.0) / 64.0).floor();
            (read - t).length_squared()
        };
        *at = near as u8;
        line.off += off(near);
    }
    line
}

impl Line {
    /// The same line from its other end, if texel `first` is past its middle: that one's number is told a bit shorter.
    fn turned(mut self, first: usize, count: usize, most: u8) -> Line {
        if self.at[first] > most / 2 {
            self.ends.swap(0, 1);
            self.last.swap(0, 1);
            self.at[..count].iter_mut().for_each(|i| *i = most - *i);
        }
        self
    }
}

fn mode_6(line: Line) -> [u8; 16] {
    let line = line.turned(0, 16, 15);
    let mut bits = Bits(0, 0);
    bits.put(1 << 6, 7);
    for k in 0..4 {
        line.ends.iter().for_each(|end| bits.put(end[k], 7));
    }
    line.last.iter().for_each(|&l| bits.put(l, 1));
    line.at.iter().enumerate().for_each(|(i, &at)| bits.put(at as u32, if i == 0 { 3 } else { 4 }));
    bits.0.to_le_bytes()
}

fn mode_5(colours: Line, holes: Line) -> [u8; 16] {
    let (colours, holes) = (colours.turned(0, 16, 3), holes.turned(0, 16, 3));
    let mut bits = Bits(0, 0);
    bits.put(1 << 5, 8);
    for k in 0..3 {
        colours.ends.iter().for_each(|end| bits.put(end[k], 7));
    }
    holes.ends.iter().for_each(|end| bits.put(end[3], 8));
    for line in [colours, holes] {
        line.at.iter().enumerate().for_each(|(i, &at)| bits.put(at as u32, if i == 0 { 1 } else { 2 }));
    }
    bits.0.to_le_bytes()
}

/// The two halves' lines, each with its own texels first to last.
fn mode_1(halves: usize, lines: [Line; 2]) -> [u8; 16] {
    let mask = HALVES[halves];
    let of = |half: u16| (0..16).filter(move |i| mask >> i & 1 == half);
    let short = [0, SHORT[halves]];
    let lines = [0, 1].map(|h| {
        let place = of(h as u16).position(|i| i == short[h]).expect("in its half");
        lines[h].turned(place, of(h as u16).count(), 7)
    });
    let mut at = [0; 16];
    for (h, line) in lines.iter().enumerate() {
        of(h as u16).zip(line.at).for_each(|(i, a)| at[i] = a);
    }
    let mut bits = Bits(0, 0);
    bits.put(1 << 1, 2);
    bits.put(halves as u32, 6);
    for k in 0..3 {
        lines.iter().flat_map(|l| l.ends).for_each(|end| bits.put(end[k], 6));
    }
    lines.iter().for_each(|l| bits.put(l.last[0], 1));
    at.iter().enumerate().for_each(|(i, &a)| bits.put(a as u32, if short.contains(&i) { 2 } else { 3 }));
    bits.0.to_le_bytes()
}

/// How far some colours are off the best line through them, by their sums: how many, each channel, and each two
/// channels multiplied.
fn strays(count: f32, sum: Vec3, squares: Vec3, mixed: Vec3) -> f32 {
    let s = squares - sum * sum / count;
    let m = mixed - Vec3::new(sum.x * sum.y, sum.x * sum.z, sum.y * sum.z) / count;
    let rows = [Vec3::new(s.x, m.x, m.y), Vec3::new(m.x, s.y, m.z), Vec3::new(m.y, m.z, s.z)];
    let mut way = if s.x >= s.y && s.x >= s.z { rows[0] } else if s.y >= s.z { rows[1] } else { rows[2] };
    for _ in 0..3 {
        let next = Vec3::new(rows[0].dot(way), rows[1].dot(way), rows[2].dot(way));
        let size = next.abs().max_element();
        if size < 1e-6 {
            return s.element_sum();
        }
        way = next / size;
    }
    let next = Vec3::new(rows[0].dot(way), rows[1].dot(way), rows[2].dot(way));
    s.element_sum() - next.dot(way) / way.length_squared()
}

/// The ways to halve these texels that leave each half nearest to a line, best first.
fn best_halves<const N: usize>(texels: &[Vec3; 16]) -> [usize; N] {
    // (in fours, which are added in one go)
    type Sums = (Vec4, Vec4, Vec4);
    let each = texels.map(|t| (t.extend(0.0), (t * t).extend(0.0), Vec4::new(t.x * t.y, t.x * t.z, t.y * t.z, 0.0)));
    let add = |a: Sums, b: &Sums| (a.0 + b.0, a.1 + b.1, a.2 + b.2);
    let whole = each.iter().fold(Default::default(), add);
    let mut best = [(f32::MAX, 0); N];
    for (halves, &mask) in HALVES.iter().enumerate() {
        let one = (0..16).filter(|i| mask >> i & 1 == 1).fold(Default::default(), |sum, i| add(sum, &each[i]));
        let count = mask.count_ones() as f32;
        let strays = |count: f32, (a, b, c): Sums| strays(count, a.truncate(), b.truncate(), c.truncate());
        let off = strays(count, one) + strays(16.0 - count, (whole.0 - one.0, whole.1 - one.1, whole.2 - one.2));
        if off < best[N - 1].0 {
            best[N - 1] = (off, halves);
            best.sort_by(|a, b| a.0.total_cmp(&b.0));
        }
    }
    best.map(|b| b.1)
}

/// A block of colours, with how solid each is where any is not wholly so.
pub(super) fn colours(block: &Block) -> [u8; 16] {
    let texels = block.map(|t| Vec4::from_array(t.map(f32::from)));
    let whole = fit(&texels, MODE_6);
    // a step off in each colour of each texel is nothing to be seen, and to try all else takes ten times as long
    if whole.off <= 48.0 {
        return mode_6(whole);
    }
    if block.iter().any(|t| t[3] < 255) {
        let colours = fit(&texels.map(|t| t.with_w(0.0)), MODE_5);
        let holes = fit(&texels.map(|t| Vec4::new(0.0, 0.0, 0.0, t.w)), MODE_5_HOLES);
        return if colours.off + holes.off < whole.off { mode_5(colours, holes) } else { mode_6(whole) };
    }
    let mut best: Option<(f32, usize, [Line; 2])> = None;
    for halves in best_halves::<2>(&texels.map(Vec4::truncate)) {
        let lines = [0, 1].map(|half| {
            let (mut own, mut count) = ([Vec4::ZERO; 16], 0);
            for (_, t) in texels.iter().enumerate().filter(|(i, _)| HALVES[halves] >> i & 1 == half) {
                own[count] = t.with_w(0.0);
                count += 1;
            }
            fit(&own[..count], MODE_1)
        });
        let off = lines[0].off + lines[1].off;
        if off < best.as_ref().map_or(whole.off, |b| b.0) {
            best = Some((off, halves, lines));
        }
    }
    best.map_or_else(|| mode_6(whole), |(_, halves, lines)| mode_1(halves, lines))
}

/// Sixteen numbers of 0 to 255 in 8 bytes: two ends, and each a number of eighths between.
fn numbers(v: &[f32; 16]) -> [u8; 8] {
    let low = v.iter().copied().fold(f32::MAX, f32::min);
    let high = v.iter().copied().fold(f32::MIN, f32::max);
    // how far each is off with these ends, and its place from the high one, in sevenths
    let off = |high: f32, low: f32, at: &mut [u32; 16]| {
        let step = (high - low) / 7.0;
        v.iter().zip(at).map(|(v, at)| {
            let k = ((high - v) / step + 0.5).clamp(0.0, 7.0).floor();
            *at = k as u32;
            (high - k * step - v).powi(2)
        }).sum::<f32>()
    };
    let (first, last) = (high.round(), low.round());
    if first <= last {
        return [first as u8, last as u8, 0, 0, 0, 0, 0, 0];
    }
    let (mut best, mut at) = ((f32::MAX, first, last, [0; 16]), [0; 16]);
    // the ends drawn in a little, which most often is nearer to more of them
    let step = ((high - low) / 28.0).max(1.0);
    for i in -1..=3 {
        for j in -1..=3 {
            let (h, l) = ((high - i as f32 * step).round().min(255.0), (low + j as f32 * step).round().max(0.0));
            if h <= l {
                continue;
            }
            let far = off(h, l, &mut at);
            if far < best.0 {
                best = (far, h, l, at);
            }
        }
    }
    let mut bits = 0u64;
    for (i, &k) in best.3.iter().enumerate() {
        // the ends are numbers 0 and 1, and those between follow
        let number = match k { 0 => 0, 7 => 1, k => k + 1 };
        bits |= (number as u64) << (3 * i);
    }
    let mut out = [0; 8];
    (out[0], out[1]) = (best.1 as u8, best.2 as u8);
    out[2..].copy_from_slice(&bits.to_le_bytes()[..6]);
    out
}

/// Two numbers a texel, each by itself: BC5.
pub(super) fn pairs(x: &[f32; 16], y: &[f32; 16]) -> [u8; 16] {
    let mut out = [0; 16];
    out[..8].copy_from_slice(&numbers(x));
    out[8..].copy_from_slice(&numbers(y));
    out
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    /// What a card reads out of a block of modes 1, 5 or 6.
    pub(crate) fn read_colours(block: [u8; 16]) -> Block {
        let (all, mut at) = (u128::from_le_bytes(block), 0);
        let mut take = |bits: u32| {
            let v = (all >> at) as u32 & ((1 << bits) - 1);
            at += bits;
            v
        };
        let mix = |a: u32, b: u32, w: u32| (((64 - w) * a + w * b + 32) >> 6) as u8;
        let mode = all.trailing_zeros();
        let mut out = [[255; 4]; 16];
        match mode {
            6 => {
                take(7);
                let ends: [[u32; 2]; 4] = std::array::from_fn(|_| [take(7), take(7)]);
                let last = [take(1), take(1)];
                for (i, t) in out.iter_mut().enumerate() {
                    let w = SIXTEENTHS[take(if i == 0 { 3 } else { 4 }) as usize];
                    *t = ends.map(|[a, b]| mix(a << 1 | last[0], b << 1 | last[1], w));
                }
            }
            5 => {
                take(8);
                let ends: [[u32; 2]; 3] = std::array::from_fn(|_| [take(7), take(7)].map(|v| v << 1 | v >> 6));
                let holes = [take(8), take(8)];
                for (i, t) in out.iter_mut().enumerate() {
                    let w = QUARTERS[take(if i == 0 { 1 } else { 2 }) as usize];
                    ends.iter().zip(&mut t[..3]).for_each(|(e, t)| *t = mix(e[0], e[1], w));
                }
                for (i, t) in out.iter_mut().enumerate() {
                    t[3] = mix(holes[0], holes[1], QUARTERS[take(if i == 0 { 1 } else { 2 }) as usize]);
                }
            }
            1 => {
                take(2);
                let halves = take(6) as usize;
                let ends: [[u32; 4]; 3] = std::array::from_fn(|_| [take(6), take(6), take(6), take(6)]);
                let last = [take(1), take(1)];
                for (i, t) in out.iter_mut().enumerate() {
                    let half = (HALVES[halves] >> i & 1) as usize;
                    let w = EIGHTHS[take(if i == 0 || i == SHORT[halves] { 2 } else { 3 }) as usize];
                    let read = |v: u32| (v << 1 | last[half]) << 1 | v >> 5;
                    ends.iter().zip(&mut t[..3]).for_each(|(e, t)| *t = mix(read(e[2 * half]), read(e[2 * half + 1]), w));
                }
            }
            _ => panic!("mode {mode} is not written"),
        }
        out
    }

    /// Blocks of every sort: even, sloping, of two colours cut every way there is, with holes, and of noise.
    pub(crate) fn samples() -> Vec<Block> {
        let mut seed = 1u32;
        let mut any = move || {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            (seed >> 24) as u8
        };
        let mut out: Vec<Block> = Vec::new();
        for k in 0..64 {
            let (a, b) = ([any(), any(), any(), 255], [any(), any(), any(), 255]);
            let slope = |i: usize, solid: u8| {
                let w = (i % 4 + i / 4) as u32;
                let mut t: [u8; 4] = std::array::from_fn(|c| ((a[c] as u32 * (6 - w) + b[c] as u32 * w) / 6) as u8);
                t[3] = solid;
                t
            };
            out.push([a; 16]);
            out.push(std::array::from_fn(|i| slope(i, 255)));
            out.push(std::array::from_fn(|i| slope(i, if i % 4 < 2 { 0 } else { 255 })));
            out.push(std::array::from_fn(|i| if HALVES[k] >> i & 1 == 1 { a } else { b }.map(|c| c.saturating_sub((i % 4) as u8 * 2)).map(|c| c.max(1))));
            out.last_mut().expect("pushed").iter_mut().for_each(|t| t[3] = 255);
            out.push(std::array::from_fn(|_| [any(), any(), any(), 255]));
        }
        out
    }

    /// The sample blocks as they are made, and one more of noise halved in each of the ways there are.
    pub(crate) fn every_way() -> Vec<[u8; 16]> {
        let samples = samples();
        let noise = samples.iter().skip(4).step_by(5).enumerate().map(|(halves, block)| {
            let lines = [0, 1].map(|half| {
                let of = |(i, t): (usize, &[u8; 4])| (HALVES[halves] >> i & 1 == half).then(|| Vec4::from_array(t.map(f32::from)).with_w(0.0));
                fit(&block.iter().enumerate().filter_map(of).collect::<Vec<_>>(), MODE_1)
            });
            mode_1(halves, lines)
        });
        samples.iter().map(colours).chain(noise).collect()
    }

    #[test]
    fn a_block_reads_back_as_it_was() {
        let far = |a: &Block, b: &Block| {
            a.iter().flatten().zip(b.iter().flatten()).map(|(a, b)| (*a as f32 - *b as f32).powi(2)).sum::<f32>() / 64.0
        };
        let mut modes = std::collections::BTreeSet::new();
        for (n, block) in samples().iter().enumerate() {
            let made = colours(block);
            modes.insert(u128::from_le_bytes(made).trailing_zeros());
            let off = far(block, &read_colours(made)).sqrt();
            // noise is not told in 16 bytes, by anybody
            let most = [1.0, 3.0, 14.0, 3.0, 60.0][n % 5];
            assert!(off <= most, "block {n}: {off} off, over {most}: {block:?}");
        }
        assert_eq!(modes.into_iter().collect::<Vec<_>>(), [1, 5, 6]);
    }

    #[test]
    fn two_numbers_read_back_as_they_were() {
        let x: [f32; 16] = std::array::from_fn(|i| 100.0 + 3.3 * i as f32);
        let y: [f32; 16] = std::array::from_fn(|i| if i % 3 == 0 { 0.0 } else { 255.0 });
        let made = pairs(&x, &y);
        let read = |b: &[u8]| -> [f32; 16] {
            let bits = u64::from_le_bytes(std::array::from_fn(|i| if i < 6 { b[2 + i] } else { 0 }));
            let (h, l) = (b[0] as f32, b[1] as f32);
            assert!(h > l);
            std::array::from_fn(|i| match bits >> (3 * i) & 7 { 0 => h, 1 => l, k => (h * (8 - k) as f32 + l * (k - 1) as f32) / 7.0 })
        };
        for (want, got) in [(x, read(&made[..8])), (y, read(&made[8..]))] {
            assert!(want.iter().zip(got).all(|(w, g)| (w - g).abs() < 4.0), "{want:?} {got:?}");
        }
        assert_eq!(pairs(&[7.0; 16], &[0.0; 16])[..2], [7, 7]);
    }
}
