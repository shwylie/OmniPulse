// QR codes, made here: some text as bytes, with the medium level of error correction, in the ten smallest
// sizes (up to 213 bytes: a link, a sign-in code). For a phone to scan off the screen.

/// Each size's blocks: the error-correction bytes a block gets, and (how many blocks, the data bytes in each)
const BLOCKS: [(usize, &[(usize, usize)]); 10] = [
    (10, &[(1, 16)]), (16, &[(1, 28)]), (26, &[(1, 44)]), (18, &[(2, 32)]), (24, &[(2, 43)]),
    (16, &[(4, 27)]), (18, &[(4, 31)]), (22, &[(2, 38), (2, 39)]), (22, &[(3, 36), (2, 37)]), (26, &[(4, 43), (1, 44)]),
];
/// Each size's small squares: where their middles are, across and down
const ALIGN: [&[usize]; 10] = [&[], &[6, 18], &[6, 22], &[6, 26], &[6, 30], &[6, 34], &[6, 22, 38], &[6, 24, 42], &[6, 26, 46], &[6, 28, 50]];

fn data_len(ver: usize) -> usize { BLOCKS[ver - 1].1.iter().map(|g| g.0 * g.1).sum() }

fn gf_mul(a: u8, b: u8) -> u8 {
    let (mut a, mut b, mut p) = (u16::from(a), b, 0u16);
    while b != 0 {
        if b & 1 != 0 { p ^= a; }
        a <<= 1;
        if a & 0x100 != 0 { a ^= 0x11D; }
        b >>= 1;
    }
    p as u8
}

/// A block's error-correction bytes
fn rs(data: &[u8], n: usize) -> Vec<u8> {
    let mut gen = vec![0u8; n];
    gen[n - 1] = 1;
    let mut root = 1u8;
    for _ in 0..n {
        for j in 0..n {
            gen[j] = gf_mul(gen[j], root);
            if j + 1 < n { gen[j] ^= gen[j + 1]; }
        }
        root = gf_mul(root, 2);
    }
    let mut rem = vec![0u8; n];
    for &b in data {
        let f = b ^ rem.remove(0);
        rem.push(0);
        for (r, g) in rem.iter_mut().zip(&gen) { *r ^= gf_mul(*g, f); }
    }
    rem
}

/// A size's fixed squares (the three corners' eyes, the dotted lines, the small squares, the one that's always
/// dark, the size's own number): the squares, and which of them are fixed (those, and where the format goes)
fn layout(ver: usize) -> (Vec<Vec<bool>>, Vec<Vec<bool>>) {
    let n = 17 + 4 * ver;
    let (mut m, mut func) = (vec![vec![false; n]; n], vec![vec![false; n]; n]);
    let mut set = |x: usize, y: usize, dark: bool| { m[y][x] = dark; func[y][x] = true; };
    for i in 0..n { set(6, i, i % 2 == 0); set(i, 6, i % 2 == 0); }
    for (cx, cy) in [(3i32, 3i32), (n as i32 - 4, 3), (3, n as i32 - 4)] {
        for dy in -4i32..=4 { for dx in -4i32..=4 {
            let (x, y, d) = (cx + dx, cy + dy, dx.abs().max(dy.abs()));
            if x >= 0 && y >= 0 && (x as usize) < n && (y as usize) < n { set(x as usize, y as usize, d != 2 && d != 4); }
        } }
    }
    let at = ALIGN[ver - 1];
    for (i, &cx) in at.iter().enumerate() { for (j, &cy) in at.iter().enumerate() {
        // (not where the eyes are)
        if (i == 0 && j == 0) || (i == 0 && j == at.len() - 1) || (i == at.len() - 1 && j == 0) { continue; }
        for dy in -2i32..=2 { for dx in -2i32..=2 { set((cx as i32 + dx) as usize, (cy as i32 + dy) as usize, dx.abs().max(dy.abs()) != 1); } }
    } }
    // (where the format goes: filled in once the pattern's chosen)
    for i in 0..9 { if i != 6 { set(8, i, false); set(i, 8, false); } }
    for i in 0..8 { set(n - 1 - i, 8, false); set(8, n - 1 - i, false); }
    set(8, n - 8, true);
    if ver >= 7 {
        let mut rem = ver as u32;
        for _ in 0..12 { rem = (rem << 1) ^ ((rem >> 11) * 0x1F25); }
        let bits = (ver as u32) << 12 | rem;
        for i in 0..18 { let (a, b, dark) = (n - 11 + i % 3, i / 3, bits >> i & 1 != 0); set(a, b, dark); set(b, a, dark); }
    }
    (m, func)
}

/// The format's fifteen bits for a pattern (with the medium level of error correction)
fn format_bits(mask: u32) -> u32 {
    let mut rem = mask;
    for _ in 0..10 { rem = (rem << 1) ^ ((rem >> 9) * 0x537); }
    (mask << 10 | rem) ^ 0x5412
}

fn put_format(m: &mut [Vec<bool>], mask: u32) {
    let (n, bits) = (m.len(), format_bits(mask));
    let bit = |i: usize| bits >> i & 1 != 0;
    for i in 0..=5 { m[i][8] = bit(i); }
    m[7][8] = bit(6);
    m[8][8] = bit(7);
    m[8][7] = bit(8);
    for i in 9..15 { m[8][14 - i] = bit(i); }
    for i in 0..8 { m[8][n - 1 - i] = bit(i); }
    for i in 8..15 { m[n - 15 + i][8] = bit(i); }
}

fn masked(mask: u32, x: usize, y: usize) -> bool {
    match mask {
        0 => (x + y) % 2 == 0,
        1 => y % 2 == 0,
        2 => x % 3 == 0,
        3 => (x + y) % 3 == 0,
        4 => (x / 3 + y / 2) % 2 == 0,
        5 => x * y % 2 + x * y % 3 == 0,
        6 => (x * y % 2 + x * y % 3) % 2 == 0,
        _ => ((x + y) % 2 + x * y % 3) % 2 == 0,
    }
}

/// The squares that carry the bytes, in the order they're filled: from the bottom right, two columns at a
/// time, up then down
fn path(func: &[Vec<bool>]) -> Vec<(usize, usize)> {
    let n = func.len();
    let mut out = Vec::new();
    let mut right = n as i32 - 1;
    while right >= 1 {
        if right == 6 { right = 5; }
        for vert in 0..n {
            for j in 0..2 {
                let x = (right - j) as usize;
                let y = if (right + 1) & 2 == 0 { n - 1 - vert } else { vert };
                if !func[y][x] { out.push((x, y)); }
            }
        }
        right -= 2;
    }
    out
}

/// How hard a pattern is to scan (lower is better): long runs, blocks, shapes like the eyes, an uneven mix
fn penalty(m: &[Vec<bool>]) -> u32 {
    let n = m.len();
    let mut p = 0u32;
    let line = |get: &dyn Fn(usize) -> bool| -> u32 {
        let (mut p, mut run, mut last) = (0u32, 0u32, None);
        for i in 0..n {
            let c = get(i);
            if Some(c) == last { run += 1; } else { if run >= 5 { p += run - 2; } run = 1; last = Some(c); }
        }
        if run >= 5 { p += run - 2; }
        // (dark, light, three dark, light, dark, with four light before or after: an eye's own shape)
        let eye = [true, false, true, true, true, false, true];
        for i in 0..n.saturating_sub(6) {
            if (0..7).all(|k| get(i + k) == eye[k]) {
                let before = i >= 4 && (1..=4).all(|k| !get(i - k));
                let after = i + 10 < n && (7..=10).all(|k| !get(i + k));
                if before || after { p += 40; }
            }
        }
        p
    };
    for y in 0..n { p += line(&|x| m[y][x]); }
    for x in 0..n { p += line(&|y| m[y][x]); }
    for y in 0..n - 1 { for x in 0..n - 1 { if m[y][x] == m[y][x + 1] && m[y][x] == m[y + 1][x] && m[y][x] == m[y + 1][x + 1] { p += 3; } } }
    let dark = m.iter().flatten().filter(|&&d| d).count() as i64;
    let total = (n * n) as i64;
    p + (((dark * 20 - total * 10).abs() + total - 1) / total - 1).max(0) as u32 * 10
}

/// The QR code for some text: its squares, row by row (true: dark). None if the text is too long (over 213
/// bytes). A border four squares wide, light, belongs around it when it's drawn
pub fn encode(text: &[u8]) -> Option<Vec<Vec<bool>>> {
    let ver = (1..=10).find(|&v| text.len() + if v < 10 { 2 } else { 3 } <= data_len(v))?;
    let (ec, groups) = BLOCKS[ver - 1];
    let total = data_len(ver);
    let mut bits: Vec<bool> = Vec::new();
    let put = |bits: &mut Vec<bool>, val: u32, n: usize| for i in (0..n).rev() { bits.push(val >> i & 1 != 0); };
    put(&mut bits, 0b0100, 4);
    put(&mut bits, text.len() as u32, if ver < 10 { 8 } else { 16 });
    for &b in text { put(&mut bits, u32::from(b), 8); }
    for _ in 0..(total * 8 - bits.len()).min(4) { bits.push(false); }
    while bits.len() % 8 != 0 { bits.push(false); }
    let mut data: Vec<u8> = bits.chunks(8).map(|c| c.iter().fold(0u8, |a, &b| a << 1 | u8::from(b))).collect();
    let mut pad = [0xECu8, 0x11].iter().cycle();
    while data.len() < total { data.push(*pad.next()?); }
    // (each block's bytes with their error correction; then all of them taken a byte at a time, block by block)
    let mut blocks: Vec<(&[u8], Vec<u8>)> = Vec::new();
    let mut at = 0;
    for &(count, len) in groups { for _ in 0..count { let d = &data[at..at + len]; blocks.push((d, rs(d, ec))); at += len; } }
    let longest = blocks.iter().map(|b| b.0.len()).max()?;
    let mut all: Vec<u8> = Vec::new();
    for i in 0..longest { for b in &blocks { if let Some(&x) = b.0.get(i) { all.push(x); } } }
    for i in 0..ec { for b in &blocks { all.push(b.1[i]); } }
    let (mut m, func) = layout(ver);
    let squares = path(&func);
    for (i, &(x, y)) in squares.iter().enumerate() { m[y][x] = all.get(i / 8).is_some_and(|b| b >> (7 - i % 8) & 1 != 0); }
    // (the pattern laid over the bytes' squares: whichever of the eight scans best)
    let mut best: Option<(u32, Vec<Vec<bool>>)> = None;
    for mask in 0..8 {
        let mut t = m.clone();
        for &(x, y) in &squares { if masked(mask, x, y) { t[y][x] = !t[y][x]; } }
        put_format(&mut t, mask);
        let p = penalty(&t);
        if best.as_ref().is_none_or(|b| p < b.0) { best = Some((p, t)); }
    }
    best.map(|b| b.1)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A QR code read back, the way a scanner does (without its mending of damage): the size from its width,
    /// the pattern from its format, the bytes from their squares, each block's error correction checked
    fn read(m: &[Vec<bool>]) -> Option<Vec<u8>> {
        let n = m.len();
        let ver = (n - 17) / 4;
        if n != 17 + 4 * ver || !(1..=10).contains(&ver) { return None; }
        let (fixed, func) = layout(ver);
        // (every fixed square is where it belongs: but for the format's, which the pattern decides)
        let mut blank = fixed.clone();
        put_format(&mut blank, 0);
        let mut it = m.to_vec();
        put_format(&mut it, 0);
        for y in 0..n { for x in 0..n { if func[y][x] && it[y][x] != blank[y][x] { return None; } } }
        let mask = (0..8).find(|&k| { let mut t = fixed.clone(); put_format(&mut t, k); (0..n).all(|y| (0..n).all(|x| !func[y][x] || t[y][x] == m[y][x])) })?;
        let squares = path(&func);
        let mut all = vec![0u8; squares.len() / 8];
        for (i, &(x, y)) in squares.iter().enumerate() { if i / 8 < all.len() && (m[y][x] != masked(mask, x, y)) { all[i / 8] |= 1 << (7 - i % 8); } }
        let (ec, groups) = BLOCKS[ver - 1];
        let lens: Vec<usize> = groups.iter().flat_map(|&(c, l)| std::iter::repeat(l).take(c)).collect();
        let mut blocks: Vec<Vec<u8>> = vec![Vec::new(); lens.len()];
        let mut at = all.iter();
        for i in 0..*lens.iter().max()? { for (b, &l) in blocks.iter_mut().zip(&lens) { if i < l { b.push(*at.next()?); } } }
        let mut ecs: Vec<Vec<u8>> = vec![Vec::new(); lens.len()];
        for _ in 0..ec { for e in ecs.iter_mut() { e.push(*at.next()?); } }
        if blocks.iter().zip(&ecs).any(|(b, e)| rs(b, ec) != *e) { return None; }
        let data: Vec<u8> = blocks.concat();
        let bit = |i: usize| data[i / 8] >> (7 - i % 8) & 1;
        let num = |from: usize, len: usize| (from..from + len).fold(0usize, |a, i| a << 1 | bit(i) as usize);
        // (its pieces, one after another: bytes as they are, or (as other makers write a run of digits) digits
        // three to ten bits)
        let (mut at, mut out) = (0usize, Vec::new());
        while at + 4 <= data.len() * 8 {
            let mode = num(at, 4);
            at += 4;
            match mode {
                4 => {
                    let count_bits = if ver < 10 { 8 } else { 16 };
                    let count = num(at, count_bits);
                    at += count_bits;
                    for _ in 0..count { out.push(num(at, 8) as u8); at += 8; }
                }
                1 => {
                    let count_bits = if ver < 10 { 10 } else { 12 };
                    let mut left = num(at, count_bits);
                    at += count_bits;
                    while left > 0 {
                        let (digits, len) = match left { 1 => (1, 4), 2 => (2, 7), _ => (3, 10) };
                        out.extend(format!("{:0digits$}", num(at, len)).bytes());
                        at += len;
                        left -= digits;
                    }
                }
                0 => break,
                _ => return None,
            }
        }
        Some(out)
    }

    fn rows(m: &[Vec<bool>]) -> Vec<String> { m.iter().map(|r| r.iter().map(|&d| if d { '#' } else { '.' }).collect()).collect() }

    /// Run by hand, to compare with what's on screen (`QR_TEXT=... cargo test -p omnipulse-core --lib
    /// qr::tests::rows_for_a_text -- --ignored --nocapture`): a text's QR code, row by row
    #[test]
    #[ignore]
    fn rows_for_a_text() {
        for r in rows(&encode(std::env::var("QR_TEXT").unwrap_or_default().as_bytes()).unwrap()) { println!("row {r}"); }
    }

    #[test]
    fn the_sums_are_the_known_ones() {
        // (the format for the medium level with the first pattern, and the seventh size's own number, as the
        // standard prints them)
        assert_eq!(format_bits(0), 0b101010000010010);
        assert_eq!(format_bits(5), 0b100000011001110);
        let (m, _) = layout(7);
        let bits: u32 = (0..18).fold(0, |a, i| a | u32::from(m[i / 3][m.len() - 11 + i % 3]) << i);
        assert_eq!(bits, 0x07C94);
        // (error correction: the standard's own worked example, its first size at the medium level)
        let data = [0x10, 0x20, 0x0C, 0x56, 0x61, 0x80, 0xEC, 0x11, 0xEC, 0x11, 0xEC, 0x11, 0xEC, 0x11, 0xEC, 0x11];
        assert_eq!(rs(&data, 10), [0xA5, 0x24, 0xD4, 0xC1, 0xED, 0x36, 0xC7, 0x87, 0x2C, 0x55]);
        // (and a well-known one: HELLO WORLD)
        let data = [32, 91, 11, 120, 209, 114, 220, 77, 67, 64, 236, 17, 236, 17, 236, 17];
        assert_eq!(rs(&data, 10), [196, 35, 39, 119, 235, 215, 231, 226, 93, 23]);
    }

    /// A QR code another maker made for a sign-in code's text (a public QR service's, 2026-12-04): the reader
    /// here reads it, so the two agree on where every square goes; and the one made here for the same text
    /// is the same size and reads the same
    #[test]
    fn another_makers_code_reads_the_same() {
        let theirs = [
            "#######..######..#####....#######",
            "#.....#..#.#.###.#..#.#.#.#.....#",
            "#.###.#.##..##...#####.##.#.###.#",
            "#.###.#.#...#.#.#..#....#.#.###.#",
            "#.###.#.#...#..#.##...###.#.###.#",
            "#.....#.###....####..##.#.#.....#",
            "#######.#.#.#.#.#.#.#.#.#.#######",
            "........#..#...#.....#.#.........",
            "#.#####..##.##.###....#...#####..",
            "#..##...#.###.#.#.####.#.##..####",
            "#..##.##..#.#..##.#...#......###.",
            "..#.#..#....#.##....##..#.##.###.",
            "..#.#####.#....#..#..##.....##.#.",
            ".#.#.#.###.#..###..#....###...###",
            "###..##......#.....##.#.#...##.#.",
            "#.###..#.###....#...####..#####..",
            "##..###.##...#...#..#.#..#.###.#.",
            ".##..#.#.....##.######.#.##.....#",
            "...####.##.#.#.#.#..#.#......###.",
            "##.###.##.#####..#####...#..###..",
            "....#.#..##...#.#..#####.#..#..#.",
            "#..###..####...#.##..##.##...####",
            "#.##..##.#.#.#####.##.####.#..##.",
            "#...#..#...###.#..#.###.#..##.###",
            "#.##.####..#.######.#.#.#######..",
            "........#.###..##..#.#..#...#.###",
            "#######..##.##.##.#...###.#.####.",
            "#.....#.######.#...###..#...####.",
            "#.###.#.#......#..##..#.#######.#",
            "#.###.#.#...##.###.....##..##.#.#",
            "#.###.#.#.#.#......###.#..#...#..",
            "#.....#...#..##.#...###.#...#.#..",
            "#######.#..##.#.......###..#...#.",
        ];
        let text = b"tuyaSmart--qrLogin?token=AZaz09test1234567890abcdefXYZ";
        let theirs: Vec<Vec<bool>> = theirs.iter().map(|r| r.chars().map(|c| c == '#').collect()).collect();
        assert_eq!(read(&theirs).as_deref(), Some(&text[..]));
        let ours = encode(text).unwrap();
        assert_eq!(ours.len(), theirs.len());
        assert_eq!(read(&ours).as_deref(), Some(&text[..]));
        println!("the same pattern chosen: {}", ours == theirs);
    }

    #[test]
    fn every_size_reads_back_as_it_was_written() {
        for len in [0usize, 1, 14, 15, 26, 27, 42, 43, 62, 63, 84, 85, 106, 107, 122, 123, 152, 153, 180, 181, 213] {
            let text: Vec<u8> = (0..len).map(|i| b"tuyaSmart--qrLogin?token=AZaz09"[i % 31] ^ (i / 31) as u8).collect();
            let m = encode(&text).unwrap_or_else(|| panic!("{len} bytes fit"));
            assert_eq!(read(&m).as_deref(), Some(&text[..]), "{len} bytes");
            // (the smallest size that holds it)
            let ver = (m.len() - 17) / 4;
            assert!(ver == 1 || len + if ver - 1 < 10 { 2 } else { 3 } > data_len(ver - 1), "{len} bytes in size {ver}");
        }
        assert!(encode(&[b'x'; 214]).is_none());
        // (the eyes, where a scanner looks first)
        let m = rows(&encode(b"hello").unwrap());
        assert_eq!(m.len(), 21);
        assert_eq!(&m[0][..8], "#######.");
        assert_eq!(&m[1][..8], "#.....#.");
        assert_eq!(&m[2][..8], "#.###.#.");
        assert_eq!(&m[6][..8], "#######.");
        assert_eq!(&m[7][..8], "........");
        assert_eq!(&m[0][13..], "#######.".chars().rev().collect::<String>());
        assert_eq!(&m[20][..8], "#######.");
    }
}
