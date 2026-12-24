//! Pure-Rust ISO 18004 QR code encoder (Byte mode, Error Correction Level L, Versions 1..=6).

const FORMAT_MASK: u16 = 0x5412;
const FORMAT_POLY: u16 = 0x537;
const GF_POLY: u16 = 0x11D;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct QrMatrix {
    pub size: usize,
    pub modules: Vec<bool>,
}

impl QrMatrix {
    pub fn get(&self, x: usize, y: usize) -> bool {
        self.modules
            .get(y * self.size + x)
            .copied()
            .unwrap_or(false)
    }
}

struct VersionSpec {
    version: usize,
    max_bytes: usize,
    data_cw_per_block: usize,
    ec_cw_per_block: usize,
    blocks: usize,
    alignment: &'static [usize],
}

const VERSIONS: [VersionSpec; 6] = [
    VersionSpec {
        version: 1,
        max_bytes: 17,
        data_cw_per_block: 19,
        ec_cw_per_block: 7,
        blocks: 1,
        alignment: &[],
    },
    VersionSpec {
        version: 2,
        max_bytes: 32,
        data_cw_per_block: 34,
        ec_cw_per_block: 10,
        blocks: 1,
        alignment: &[6, 18],
    },
    VersionSpec {
        version: 3,
        max_bytes: 53,
        data_cw_per_block: 55,
        ec_cw_per_block: 15,
        blocks: 1,
        alignment: &[6, 22],
    },
    VersionSpec {
        version: 4,
        max_bytes: 78,
        data_cw_per_block: 80,
        ec_cw_per_block: 20,
        blocks: 1,
        alignment: &[6, 26],
    },
    VersionSpec {
        version: 5,
        max_bytes: 106,
        data_cw_per_block: 108,
        ec_cw_per_block: 26,
        blocks: 1,
        alignment: &[6, 30],
    },
    VersionSpec {
        version: 6,
        max_bytes: 134,
        data_cw_per_block: 68,
        ec_cw_per_block: 18,
        blocks: 2,
        alignment: &[6, 34],
    },
];

/// Encodes UTF-8/byte data up to 134 bytes into an ISO 18004 Level-L QR code matrix.
pub fn encode_qr(data: &[u8]) -> Option<QrMatrix> {
    let spec = VERSIONS.iter().find(|v| data.len() <= v.max_bytes)?;
    let size = 17 + 4 * spec.version;
    let total_data_cw = spec.data_cw_per_block * spec.blocks;
    let data_cw = build_data_codewords(data, total_data_cw);
    let interleaved = build_interleaved_codewords(&data_cw, spec);

    let mut is_function = vec![false; size * size];
    let mut base = vec![false; size * size];
    place_function_patterns(size, spec, &mut base, &mut is_function);
    place_data_bits(size, &interleaved, &is_function, &mut base);

    let mut best_mask = 0u8;
    let mut best_score = u32::MAX;
    let mut best_modules = base.clone();

    for mask in 0..8u8 {
        let mut candidate = base.clone();
        apply_mask_and_format(size, mask, &is_function, &mut candidate);
        let score = penalty_score(size, &candidate);
        if score < best_score {
            best_score = score;
            best_mask = mask;
            best_modules = candidate;
        }
    }
    let _ = best_mask;

    Some(QrMatrix {
        size,
        modules: best_modules,
    })
}

fn build_data_codewords(data: &[u8], total_data_cw: usize) -> Vec<u8> {
    let mut bits = Vec::with_capacity(total_data_cw * 8);
    // Byte mode indicator = 0100 (4 bits)
    push_bits(&mut bits, 0b0100, 4);
    // 8-bit character count indicator for versions 1..=9
    push_bits(&mut bits, data.len() as u32, 8);
    for &b in data {
        push_bits(&mut bits, b as u32, 8);
    }

    let capacity_bits = total_data_cw * 8;
    let terminator = (capacity_bits - bits.len()).min(4);
    push_bits(&mut bits, 0, terminator);
    while bits.len() % 8 != 0 {
        bits.push(false);
    }

    let mut codewords = Vec::with_capacity(total_data_cw);
    for chunk in bits.chunks(8) {
        let mut byte = 0u8;
        for (i, &bit) in chunk.iter().enumerate() {
            if bit {
                byte |= 1 << (7 - i);
            }
        }
        codewords.push(byte);
    }
    let pads = [0xECu8, 0x11u8];
    let mut pad_idx = 0usize;
    while codewords.len() < total_data_cw {
        codewords.push(pads[pad_idx % 2]);
        pad_idx += 1;
    }
    codewords
}

fn push_bits(out: &mut Vec<bool>, val: u32, count: usize) {
    for shift in (0..count).rev() {
        out.push(((val >> shift) & 1) != 0);
    }
}

fn build_interleaved_codewords(data_cw: &[u8], spec: &VersionSpec) -> Vec<u8> {
    let divisor = rs_generator_poly(spec.ec_cw_per_block);
    let mut blocks_data = Vec::with_capacity(spec.blocks);
    let mut blocks_ec = Vec::with_capacity(spec.blocks);
    for b in 0..spec.blocks {
        let start = b * spec.data_cw_per_block;
        let slice = &data_cw[start..start + spec.data_cw_per_block];
        blocks_ec.push(rs_compute_remainder(slice, &divisor));
        blocks_data.push(slice);
    }

    let mut out = Vec::with_capacity(data_cw.len() + spec.blocks * spec.ec_cw_per_block);
    for i in 0..spec.data_cw_per_block {
        for block in &blocks_data {
            out.push(block[i]);
        }
    }
    for i in 0..spec.ec_cw_per_block {
        for ec in &blocks_ec {
            out.push(ec[i]);
        }
    }
    out
}

fn gf_mul(mut a: u8, mut b: u8) -> u8 {
    let mut r = 0u8;
    for _ in 0..8 {
        if (b & 1) != 0 {
            r ^= a;
        }
        let hi = (a & 0x80) != 0;
        a <<= 1;
        if hi {
            a ^= (GF_POLY & 0xFF) as u8;
        }
        b >>= 1;
    }
    r
}

fn rs_generator_poly(degree: usize) -> Vec<u8> {
    let mut poly = vec![1u8];
    let mut alpha = 1u8;
    for _ in 0..degree {
        let mut next = vec![0u8; poly.len() + 1];
        for (i, &coef) in poly.iter().enumerate() {
            next[i] ^= coef;
            next[i + 1] ^= gf_mul(coef, alpha);
        }
        poly = next;
        alpha = gf_mul(alpha, 2);
    }
    poly
}

fn rs_compute_remainder(data: &[u8], generator: &[u8]) -> Vec<u8> {
    let ec_len = generator.len() - 1;
    let mut rem = vec![0u8; ec_len];
    for &byte in data {
        let factor = byte ^ rem[0];
        rem.copy_within(1.., 0);
        rem[ec_len - 1] = 0;
        for (i, slot) in rem.iter_mut().enumerate() {
            *slot ^= gf_mul(generator[i + 1], factor);
        }
    }
    rem
}

fn set_fn_module(
    size: usize,
    x: usize,
    y: usize,
    val: bool,
    mods: &mut [bool],
    is_fn: &mut [bool],
) {
    let idx = y * size + x;
    mods[idx] = val;
    is_fn[idx] = true;
}

fn place_finder(size: usize, ox: usize, oy: usize, mods: &mut [bool], is_fn: &mut [bool]) {
    for dy in -1i32..=7 {
        for dx in -1i32..=7 {
            let x = ox as i32 + dx;
            let y = oy as i32 + dy;
            if x < 0 || y < 0 || x >= size as i32 || y >= size as i32 {
                continue;
            }
            let dark = (0..=6).contains(&dx)
                && (0..=6).contains(&dy)
                && (dx == 0
                    || dx == 6
                    || dy == 0
                    || dy == 6
                    || ((2..=4).contains(&dx) && (2..=4).contains(&dy)));
            set_fn_module(size, x as usize, y as usize, dark, mods, is_fn);
        }
    }
}

fn place_alignment(size: usize, cx: usize, cy: usize, mods: &mut [bool], is_fn: &mut [bool]) {
    for dy in -2i32..=2 {
        for dx in -2i32..=2 {
            let dist = dx.abs().max(dy.abs());
            let dark = dist != 1;
            set_fn_module(
                size,
                (cx as i32 + dx) as usize,
                (cy as i32 + dy) as usize,
                dark,
                mods,
                is_fn,
            );
        }
    }
}

fn place_function_patterns(size: usize, spec: &VersionSpec, mods: &mut [bool], is_fn: &mut [bool]) {
    // Timing patterns first so finders cleanly assert separator borders
    for i in 0..size {
        let dark = i % 2 == 0;
        set_fn_module(size, i, 6, dark, mods, is_fn);
        set_fn_module(size, 6, i, dark, mods, is_fn);
    }

    place_finder(size, 0, 0, mods, is_fn);
    place_finder(size, size - 7, 0, mods, is_fn);
    place_finder(size, 0, size - 7, mods, is_fn);

    let align = spec.alignment;
    for (iy, &cy) in align.iter().enumerate() {
        for (ix, &cx) in align.iter().enumerate() {
            let near_tl = ix == 0 && iy == 0;
            let near_tr = ix == align.len() - 1 && iy == 0;
            let near_bl = ix == 0 && iy == align.len() - 1;
            if !near_tl && !near_tr && !near_bl {
                place_alignment(size, cx, cy, mods, is_fn);
            }
        }
    }

    // Reserve format information cells
    for i in 0..=8 {
        if i != 6 {
            set_fn_module(size, 8, i, false, mods, is_fn);
            set_fn_module(size, i, 8, false, mods, is_fn);
        }
    }
    for i in (size - 8)..size {
        set_fn_module(size, 8, i, false, mods, is_fn);
        set_fn_module(size, i, 8, false, mods, is_fn);
    }
    // Fixed dark module
    set_fn_module(size, 8, 4 * spec.version + 9, true, mods, is_fn);
}

fn place_data_bits(size: usize, codewords: &[u8], is_fn: &[bool], mods: &mut [bool]) {
    let mut bit_idx = 0usize;
    let total_bits = codewords.len() * 8;
    let mut right = (size as i32) - 1;
    let mut upward = true;

    while right >= 1 {
        if right == 6 {
            right -= 1;
        }
        for step in 0..size {
            let y = if upward { size - 1 - step } else { step };
            for dx in [0i32, -1i32] {
                let x = (right + dx) as usize;
                let idx = y * size + x;
                if !is_fn[idx] {
                    let bit = if bit_idx < total_bits {
                        let cw = codewords[bit_idx / 8];
                        ((cw >> (7 - (bit_idx % 8))) & 1) != 0
                    } else {
                        false
                    };
                    mods[idx] = bit;
                    bit_idx += 1;
                }
            }
        }
        right -= 2;
        upward = !upward;
    }
}

/// Computes the 15-bit BCH(15,5) + mask format bits for EC Level L (`01`) and mask `0..=7`.
pub fn format_bits_level_l(mask: u8) -> u16 {
    let data = 0b01_000u16 | ((mask as u16) & 0b111);
    let mut rem = data << 10;
    for shift in (10..15).rev() {
        if ((rem >> shift) & 1) != 0 {
            rem ^= FORMAT_POLY << (shift - 10);
        }
    }
    ((data << 10) | rem) ^ FORMAT_MASK
}

fn mask_bit(mask: u8, x: usize, y: usize) -> bool {
    match mask {
        0 => (x + y).is_multiple_of(2),
        1 => y.is_multiple_of(2),
        2 => x.is_multiple_of(3),
        3 => (x + y).is_multiple_of(3),
        4 => ((y / 2) + (x / 3)).is_multiple_of(2),
        5 => (x * y) % 2 + (x * y) % 3 == 0,
        6 => ((x * y) % 2 + (x * y) % 3).is_multiple_of(2),
        7 => ((x + y) % 2 + (x * y) % 3).is_multiple_of(2),
        _ => false,
    }
}

fn apply_mask_and_format(size: usize, mask: u8, is_fn: &[bool], mods: &mut [bool]) {
    for y in 0..size {
        for x in 0..size {
            let idx = y * size + x;
            if !is_fn[idx] && mask_bit(mask, x, y) {
                mods[idx] = !mods[idx];
            }
        }
    }

    let fmt = format_bits_level_l(mask);
    // Bits 0..=14 placed LSB->MSB according to ISO 18004 Figure 25
    for i in 0..15 {
        let bit = ((fmt >> i) & 1) != 0;
        // Strip 1: vertical at x=8
        if i < 6 {
            mods[i * size + 8] = bit;
        } else if i < 8 {
            mods[(i + 1) * size + 8] = bit;
        } else {
            mods[(size - 15 + i) * size + 8] = bit;
        }

        // Strip 2: horizontal at y=8
        if i < 8 {
            mods[8 * size + (size - 1 - i)] = bit;
        } else if i < 9 {
            mods[8 * size + (15 - i)] = bit;
        } else {
            mods[8 * size + (14 - i)] = bit;
        }
    }
}

fn penalty_score(size: usize, mods: &[bool]) -> u32 {
    let mut score = 0u32;

    // Rule 1: adjacent modules in row/column
    for y in 0..size {
        let mut run_color = mods[y * size];
        let mut run_len = 1u32;
        for x in 1..size {
            let c = mods[y * size + x];
            if c == run_color {
                run_len += 1;
            } else {
                if run_len >= 5 {
                    score += 3 + (run_len - 5);
                }
                run_color = c;
                run_len = 1;
            }
        }
        if run_len >= 5 {
            score += 3 + (run_len - 5);
        }
    }
    for x in 0..size {
        let mut run_color = mods[x];
        let mut run_len = 1u32;
        for y in 1..size {
            let c = mods[y * size + x];
            if c == run_color {
                run_len += 1;
            } else {
                if run_len >= 5 {
                    score += 3 + (run_len - 5);
                }
                run_color = c;
                run_len = 1;
            }
        }
        if run_len >= 5 {
            score += 3 + (run_len - 5);
        }
    }

    // Rule 2: 2x2 blocks of same color
    for y in 0..size - 1 {
        for x in 0..size - 1 {
            let c = mods[y * size + x];
            if mods[y * size + x + 1] == c
                && mods[(y + 1) * size + x] == c
                && mods[(y + 1) * size + x + 1] == c
            {
                score += 3;
            }
        }
    }

    // Rule 4: dark module balance
    let dark = mods.iter().filter(|&&b| b).count() as i32;
    let total = (size * size) as i32;
    let k = ((dark * 20 - total * 10).abs() + total - 1) / total;
    score += ((k - 1).max(0) as u32) * 10;

    score
}

#[cfg(test)]
mod tests {
    use super::{encode_qr, format_bits_level_l};

    #[test]
    fn format_bits_match_iso_18004_vectors() {
        assert_eq!(format_bits_level_l(0), 0x77C4);
        assert_eq!(format_bits_level_l(1), 0x72F3);
    }

    #[test]
    fn encodes_urls_into_valid_finder_bounded_qr_matrices() {
        let small = encode_qr(b"SuperiorIsland").unwrap();
        assert_eq!(small.size, 21);
        // Top-left 7x7 finder corners must be dark
        assert!(small.get(0, 0));
        assert!(small.get(6, 0));
        assert!(small.get(0, 6));
        assert!(small.get(3, 3));
        assert!(!small.get(1, 1));
        assert!(!small.get(7, 0));

        let url = encode_qr(b"http://192.168.1.42:54321/?t=0123456789abcdef").unwrap();
        assert_eq!(url.size, 29);

        let v6 = encode_qr(&[b'A'; 120]).unwrap();
        assert_eq!(v6.size, 41);
        assert!(encode_qr(&[b'A'; 200]).is_none());
    }
}
