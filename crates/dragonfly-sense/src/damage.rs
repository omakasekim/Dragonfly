//! Texts with random damage, the same on every computer. `DRAGONFLY_ROUNDS=20000 cargo test damage` looks for longer.

/// A small generator (xorshift64*).
pub(crate) struct Dice(u64);

impl Dice {
    pub fn new(seed: u64) -> Dice {
        Dice(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }

    pub fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        (self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 33) as usize % n.max(1)
    }

    pub fn pick<'a, T: ?Sized>(&mut self, all: &[&'a T]) -> &'a T {
        all[self.below(all.len())]
    }

    /// A place between two characters.
    fn place(&mut self, text: &str) -> usize {
        text.floor_char_boundary(self.below(text.len() + 1))
    }

    pub fn stretch(&mut self, text: &str, most: usize) -> std::ops::Range<usize> {
        let from = self.place(text);
        from..text.ceil_char_boundary((from + self.below(most) + 1).min(text.len()))
    }

    /// Between one and four changes.
    pub fn damage(&mut self, text: &str, pieces: &[&str]) -> String {
        let mut out = text.to_string();
        for _ in 0..=self.below(4) {
            let at = self.stretch(&out, 60);
            let old = out[at.clone()].to_string();
            let new = match self.below(8) {
                0 => String::new(),
                1 => old.repeat(2),
                2 => digits_of(&old, ['٠', '０', '०'][self.below(3)]),
                3 => old.to_uppercase(),
                4 => format!("{old}\n"),
                _ => format!("{}{}{old}", self.pick(&["", " "]), self.pick(pieces)),
            };
            out.replace_range(at, &new);
        }
        out
    }
}

/// The same with the digits of another script, given by its zero.
pub(crate) fn digits_of(text: &str, zero: char) -> String {
    let of = |c: char| c.to_digit(10).and_then(|d| char::from_u32(zero as u32 + d)).unwrap_or(c);
    text.chars().map(of).collect()
}

/// The seeds to try. Few are enough for every day; `DRAGONFLY_ROUNDS` takes a number or a range such as `5996..5997`.
pub(crate) fn rounds(usual: u64) -> std::ops::Range<u64> {
    let Ok(wish) = std::env::var("DRAGONFLY_ROUNDS") else { return 0..usual };
    let number = |t: &str| t.trim().parse::<u64>().expect("DRAGONFLY_ROUNDS is a number or a range");
    match wish.split_once("..") {
        Some((from, to)) => number(from)..number(to),
        None => 0..number(&wish),
    }
}
