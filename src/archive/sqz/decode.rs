//! Method 1. Stop only on a token boundary at the end of a declared block.
use super::*;

struct Input<'a> {
    bytes: &'a [u8],
    at: usize,
}
impl Input<'_> {
    fn get(&mut self, n: usize) -> Result<usize> {
        if self.at + n > self.bytes.len() * 8 {
            return Err(Error::Changed);
        }
        let mut v = 0;
        for _ in 0..n {
            v = (v << 1) | usize::from((self.bytes[self.at / 8] >> (7 - self.at % 8)) & 1);
            self.at += 1;
        }
        Ok(v)
    }
    fn table(&mut self, alphabet: usize, special: bool) -> Result<Tree> {
        let n = self.get(5)?;
        if n > alphabet {
            return Err(Error::Changed);
        }
        if n == 0 {
            return Tree::single(self.get(5)?, alphabet);
        }
        let mut widths = Vec::with_capacity(n);
        while widths.len() < n {
            let mut width = self.get(3)?;
            if width == 7 {
                while self.get(1)? != 0 {
                    width += 1;
                    if width > 16 {
                        return Err(Error::Changed);
                    }
                }
            }
            widths.push(width);
            if special && widths.len() == 3 {
                widths.resize(3 + self.get(2)?, 0);
            }
        }
        Tree::new(&widths)
    }
    fn literals(&mut self) -> Result<Tree> {
        let pre = self.table(19, true)?;
        let n = self.get(9)?;
        if n == 0 {
            return Tree::single(self.get(9)?, 511);
        }
        let mut widths = Vec::with_capacity(n);
        while widths.len() < n {
            let run = match pre.symbol(self)? {
                0 => 1,
                1 => 3 + self.get(4)?,
                2 => {
                    let mut total = 20;
                    loop {
                        let add = self.get(7)?;
                        total += add;
                        if total > n {
                            return Err(Error::Changed);
                        }
                        if add < 127 {
                            break;
                        }
                    }
                    total
                }
                v => {
                    widths.push(v - 2);
                    continue;
                }
            };
            if widths.len() + run > n {
                return Err(Error::Changed);
            }
            widths.resize(widths.len() + run, 0);
        }
        Tree::new(&widths)
    }
}

struct Tree {
    first: [usize; 17],
    end: [usize; 17],
    symbols: Vec<usize>,
}
impl Tree {
    fn single(symbol: usize, n: usize) -> Result<Self> {
        if symbol >= n {
            return Err(Error::Changed);
        }
        let mut end = [0; 17];
        end[0] = 1;
        Ok(Self {
            first: [0; 17],
            end,
            symbols: vec![symbol],
        })
    }
    fn new(widths: &[usize]) -> Result<Self> {
        let mut tree = Self {
            first: [0; 17],
            end: [0; 17],
            symbols: Vec::with_capacity(widths.len()),
        };
        let mut code = 0;
        for i in 1..=16 {
            code *= 2;
            tree.first[i] = code - tree.symbols.len();
            for (symbol, &width) in widths.iter().enumerate() {
                if width == i {
                    code += 1;
                    tree.symbols.push(symbol);
                }
            }
            if code > 1 << i {
                return Err(Error::Changed);
            }
            tree.end[i] = code;
        }
        if tree.symbols.is_empty() {
            return Err(Error::Changed);
        }
        Ok(tree)
    }
    fn symbol(&self, input: &mut Input<'_>) -> Result<usize> {
        if self.end[0] == 1 {
            return Ok(self.symbols[0]);
        }
        let mut code = 0;
        for i in 1..=16 {
            code = code * 2 + input.get(1)?;
            if code < self.end[i] {
                return Ok(self.symbols[code - self.first[i]]);
            }
        }
        Err(Error::Changed)
    }
}

pub(super) fn expand(bytes: &[u8], size: usize, p: &Progress) -> Result<Vec<u8>> {
    let mut input = Input { bytes, at: 0 };
    let mut out = Vec::new();
    let mut blocks = 0;
    while out.len() < size {
        p.check()?;
        blocks += 1;
        if blocks > 65536 {
            return Err(Error::Limit);
        }
        let tokens = input.get(14)?;
        if tokens == 0 {
            return Err(Error::Changed);
        }
        let main = input.literals()?;
        let distances = input.table(31, false)?;
        for _ in 0..tokens {
            if out.len() == size {
                return Err(Error::Changed);
            }
            let s = main.symbol(&mut input)?;
            if s < 256 {
                out.push(s as u8);
                continue;
            }
            let len = if s < 448 {
                s - 253
            } else {
                195 + 2 * (s - 448) + input.get(1)?
            };
            let slot = distances.symbol(&mut input)?;
            let d = 1 + match slot {
                0 | 1 => slot,
                2..=15 => (1 << (slot - 1)) + input.get(slot - 1)?,
                _ => return Err(Error::Changed),
            };
            if len > size - out.len() {
                return Err(Error::Changed);
            }
            for _ in 0..len {
                let b = if d > out.len() {
                    if d - out.len() <= 64 { b' ' } else { 0 }
                } else {
                    out[out.len() - d]
                };
                out.push(b);
            }
        }
    }
    let tail = bytes.len() * 8 - input.at;
    if tail > 15 || input.get(tail)? != 0 {
        return Err(Error::Changed);
    }
    Ok(out)
}
