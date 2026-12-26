//! HA HSC. Encoder and decoder use the same order-4 PPM model.
//! Slot replacement order and the frequency budget are part of the wire format.
use super::{Error, Progress, Result, coding::Coder};
use std::collections::HashMap;

const SLOTS: usize = 10000;
const EXTRA: usize = 32760 - SLOTS;
const END: u16 = 256;

#[derive(Default)]
struct Context {
    key: u64,
    newer: usize,
    older: usize,
    // Insertion order determines cumulative intervals.
    symbols: Vec<(u8, u16)>,
    total: u32,
    refresh: u8,
}

impl Context {
    fn observe(&mut self, byte: u8, hit: Option<usize>) {
        let freq = if let Some(i) = hit {
            self.symbols[i].1 += 1;
            self.symbols[i].1
        } else {
            self.symbols.push((byte, 1));
            1
        };
        self.total += 1;
        if 2 * u32::from(freq) < self.total / self.symbols.len() as u32 {
            self.refresh = self.refresh.saturating_sub(1);
        } else if self.refresh < 4 {
            self.refresh += 1;
        }
        if self.refresh == 0 || self.total >= 8000 {
            self.refresh += 1;
            self.total = 0;
            for (_, n) in &mut self.symbols {
                *n = (*n / 2).max(1);
                self.total += u32::from(*n);
            }
        }
    }

    // Free the least frequent symbols. If a scan from the head only
    // reaches a survivor in the final slot, that slot keeps its frequency.
    fn prune(&mut self) -> usize {
        let old = self.symbols.len();
        let divisor = self.symbols.iter().map(|s| s.1).min().unwrap() + 1;
        if self.symbols[..old - 1].iter().all(|s| s.1 < divisor) {
            self.symbols[0] = self.symbols[old - 1];
            self.symbols.truncate(1);
            self.total = u32::from(self.symbols[0].1);
        } else {
            self.symbols.retain(|s| s.1 >= divisor);
            self.total = 0;
            for (_, n) in &mut self.symbols {
                *n /= divisor;
                self.total += u32::from(*n);
            }
        }
        old - self.symbols.len()
    }

    fn escape(&self, rare: u32, initial: u8) -> u32 {
        let n = self.symbols.len() as u32;
        if self.total == 1 {
            return 1 + u32::from(initial >= 16);
        }
        if n == 256 {
            return 1;
        }
        if n > 1 && n * 2 >= self.total {
            let boost = if n == self.total { n / 2 } else { 0 };
            (rare * 2 * n / self.total + boost).max(1)
        } else {
            rare.max(1)
        }
    }

    fn choose(
        &self,
        c: &mut Coder,
        wanted: u16,
        excluded: &[bool; 256],
        initial: u8,
        streak: u8,
    ) -> Result<Option<usize>> {
        let scale = if streak == 10 && self.total <= 4 {
            4
        } else if streak >= 5 {
            2
        } else {
            1
        };
        let mut rare = 0;
        let mut sum = 0;
        for &(b, n) in &self.symbols {
            if !excluded[b as usize] {
                rare += u32::from(n < 3);
                sum += u32::from(n) * scale;
            }
        }
        let escape = self.escape(rare, initial);
        let total = sum + escape;
        let target = c.input.map(|_| c.target(total));
        let mut before = 0;
        for (i, &(b, n)) in self.symbols.iter().enumerate() {
            if excluded[b as usize] {
                continue;
            }
            let weight = u32::from(n) * scale;
            if target.map_or(u16::from(b) == wanted, |v| v < before + weight) {
                c.span(before, weight, total)?;
                return Ok(Some(i));
            }
            before += weight;
        }
        c.span(sum, escape, total)?;
        Ok(None)
    }
}

struct Model {
    history: u32,
    slots: Vec<Context>,
    index: HashMap<u64, usize>,
    first: usize,
    last: usize,
    initial: [u8; 5],
    streak: u8,
    spare: usize,
    cursor: usize,
    order4_evictions: usize,
}

impl Model {
    fn new() -> Self {
        let slots = (0..SLOTS)
            .map(|i| Context {
                newer: i.saturating_sub(1),
                older: i + 1,
                ..Default::default()
            })
            .collect();
        Self {
            history: 0,
            slots,
            index: HashMap::with_capacity(SLOTS),
            first: 0,
            last: SLOTS - 1,
            initial: [16, 15, 15, 15, 15],
            streak: 0,
            spare: EXTRA,
            cursor: 0,
            order4_evictions: 0,
        }
    }

    fn key(&self, order: usize) -> u64 {
        let tag = 1u64 << (order * 8);
        tag | (u64::from(self.history) & (tag - 1))
    }

    fn promote(&mut self, i: usize) {
        if i == self.first {
            return;
        }
        let (a, b) = (self.slots[i].newer, self.slots[i].older);
        if i == self.last {
            self.last = a
        } else {
            self.slots[a].older = b;
            self.slots[b].newer = a;
        }
        self.slots[self.first].newer = i;
        self.slots[i].older = self.first;
        self.first = i;
    }

    fn insert(&mut self, order: usize, b: u8) {
        let key = self.key(order);
        let i = self.last;
        self.promote(i);
        let slot = &mut self.slots[i];
        if slot.key != 0 {
            self.index.remove(&slot.key);
            if slot.key >= 1 << 32 {
                self.order4_evictions += 1;
            }
            self.spare += slot.symbols.len() - 1;
        }
        self.index.insert(key, i);
        slot.key = key;
        slot.symbols.clear();
        slot.symbols.push((b, 1));
        slot.total = 1;
        slot.refresh = 4;
    }

    fn reclaim(&mut self, pending: &[(usize, Option<usize>)]) -> Result<()> {
        for _ in 0..SLOTS {
            self.cursor = (self.cursor + 1) % SLOTS;
            let slot = &mut self.slots[self.cursor];
            if slot.symbols.len() > 1 && !pending.iter().any(|s| s.0 == self.cursor) {
                self.spare += slot.prune();
                return Ok(());
            }
        }
        Err(Error::Changed)
    }

    fn symbol(&mut self, c: &mut Coder, wanted: u16) -> Result<u16> {
        let mut excluded = [false; 256];
        let mut pending = [(0, None); 5];
        let mut depth = 0;
        let mut start = 0;
        let mut symbol = END;
        for order in (0..=4).rev() {
            let Some(&i) = self.index.get(&self.key(order)) else {
                continue;
            };
            if depth == 0 {
                start = order + 1;
            }
            let slot = &self.slots[i];
            let hit = slot.choose(c, wanted, &excluded, self.initial[order], self.streak)?;
            pending[depth] = (i, hit);
            depth += 1;
            if slot.total == 1 {
                let x = &mut self.initial[order];
                *x = if hit.is_some() {
                    x.saturating_sub(1)
                } else {
                    (*x + 1).min(32)
                };
            }
            if let Some(pos) = hit {
                symbol = u16::from(slot.symbols[pos].0);
                self.streak = (self.streak + 1).min(10);
                self.promote(i);
                break;
            }
            self.streak = 0;
            for &(b, _) in &slot.symbols {
                excluded[b as usize] = true
            }
        }
        if symbol == END {
            let unseen = excluded.iter().filter(|&&x| !x).count();
            let rank = if c.input.is_none() {
                excluded[..wanted as usize].iter().filter(|&&x| !x).count()
            } else {
                0
            };
            let rank = c.uniform(rank, unseen + 1)?;
            if rank == unseen {
                return Ok(END);
            }
            symbol = excluded
                .iter()
                .enumerate()
                .filter(|(_, x)| !**x)
                .nth(rank)
                .ok_or(Error::Changed)?
                .0 as u16;
        }
        let b = symbol as u8;
        for k in (0..depth).rev() {
            let (i, hit) = pending[k];
            if hit.is_none() {
                if self.spare == 0 {
                    self.reclaim(&pending[..=k])?;
                }
                self.spare -= 1;
            }
            self.slots[i].observe(b, hit);
        }
        // Once 2500 order-4 slots have been discarded the encoder stops
        // creating new ones. Existing order-4 contexts are still consulted.
        let highest = if self.order4_evictions >= 2500 { 3 } else { 4 };
        for order in (start..=highest).rev() {
            self.insert(order, b);
        }
        self.history = (self.history << 8) | u32::from(b);
        Ok(symbol)
    }
}

pub(super) fn encode(bytes: &[u8], max_packed: usize, p: &Progress) -> Result<Option<Vec<u8>>> {
    let mut c = Coder::new(None)?;
    let mut m = Model::new();
    for part in bytes.chunks(4096) {
        p.check()?;
        if c.output.len() >= max_packed {
            return Ok(None);
        }
        for &b in part {
            m.symbol(&mut c, u16::from(b))?;
        }
    }
    m.symbol(&mut c, END)?;
    let data = c.finish();
    Ok((data.len() < max_packed).then_some(data))
}

pub(super) fn decode(raw: &[u8], size: usize, p: &Progress) -> Result<Vec<u8>> {
    let mut c = Coder::new(Some(raw))?;
    let mut m = Model::new();
    let mut data = Vec::with_capacity(size.min(1 << 20));
    for i in 0..=size {
        if i % 4096 == 0 {
            p.check()?
        }
        let symbol = m.symbol(&mut c, 0)?;
        if symbol == END {
            return if i == size {
                Ok(data)
            } else {
                Err(Error::Changed)
            };
        }
        if i == size {
            return Err(Error::Changed);
        }
        data.push(symbol as u8);
    }
    Err(Error::Changed)
}
