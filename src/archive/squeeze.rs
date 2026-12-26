//! RLE90 and static Huffman coding shared by SQ and ARC method 4.
use super::{
    dos::{Bits, blocks},
    *,
};
use std::{cmp::Reverse, collections::BinaryHeap};

const EOF: usize = 256;

// Start a fresh run at each block boundary. Fixed block sizes give identical
// RLE on the sizing and output passes, even when the source delivers short reads.
pub(super) fn pack_runs(mut data: &[u8], buf: &mut Vec<u8>) {
    buf.clear();
    while let Some(&b) = data.first() {
        buf.push(b);
        if b == 0x90 {
            buf.push(0);
            data = &data[1..];
            continue;
        }
        let n = data.iter().take(255).take_while(|&&v| v == b).count();
        if n >= 4 {
            buf.extend([0x90, n as u8]);
        } else {
            buf.extend_from_slice(&data[1..n]);
        }
        data = &data[n..];
    }
}

pub(super) struct Tree {
    nodes: Vec<[usize; 2]>,
    codes: [(u16, u8); 257],
    pub(super) size: u64,
}
impl Tree {
    pub(super) fn build(mut freq: [u64; 257]) -> Self {
        freq[EOF] = 1;
        let mut weights = freq;
        // Rebalance when a very skewed histogram would exceed 16 bits.
        // Nonzero weights stay nonzero and converge to a uniform alphabet.
        loop {
            if let Some(tree) = Self::try_build(&weights, &freq) {
                return tree;
            }
            for weight in &mut weights {
                *weight = weight.div_ceil(2);
            }
        }
    }
    fn try_build(weights: &[u64; 257], freq: &[u64; 257]) -> Option<Self> {
        let mut heap: BinaryHeap<_> = weights
            .iter()
            .enumerate()
            .filter(|&(_, &n)| n != 0)
            .map(|(i, &n)| Reverse((n, i)))
            .collect();
        let mut nodes = Vec::new();
        while heap.len() > 1 {
            let Reverse((a, left)) = heap.pop()?;
            let Reverse((b, right)) = heap.pop()?;
            heap.push(Reverse((a + b, 257 + nodes.len())));
            nodes.push([left, right]);
        }
        let mut codes = [(0u16, 0u8); 257];
        let Reverse((_, root)) = heap.pop()?;
        let mut stack = vec![(root, 0u16, 0u8)];
        let mut bits = 0;
        while let Some((i, code, len)) = stack.pop() {
            if i <= EOF {
                codes[i] = (code, len);
                bits += freq[i] * u64::from(len);
            } else {
                // Skip trees beyond classic Squeeze's 16-bit code limit.
                if len >= 16 {
                    return None;
                }
                let [left, right] = nodes[i - 257];
                stack.push((left, code, len + 1));
                stack.push((right, code | (1 << len), len + 1));
            }
        }
        let size = 2 + 4 * nodes.len() as u64 + bits.div_ceil(8);
        Some(Self { nodes, codes, size })
    }
    fn header(&self, dst: &mut impl Write) -> io::Result<()> {
        dst.write_all(&(self.nodes.len() as u16).to_le_bytes())?;
        // Squeeze numbers internal nodes from the root, leaves from -1 to -257.
        let root = EOF + self.nodes.len();
        for &child in self.nodes.iter().rev().flatten() {
            let wire = if child <= EOF {
                -1 - child as i16
            } else {
                (root - child) as i16
            };
            dst.write_all(&wire.to_le_bytes())?;
        }
        Ok(())
    }
    pub(super) fn encode(
        &self,
        dst: &mut impl Write,
        src: &mut impl Read,
        size: u64,
        p: &Progress,
    ) -> Result<()> {
        let mut buf = Vec::new();
        self.header(dst)?;
        let mut bits = Bits::default();
        blocks(src, size, p, |raw| {
            pack_runs(raw, &mut buf);
            for &b in &buf {
                let (code, width) = self.codes[b as usize];
                bits.put(dst, code, width)?;
            }
            Ok(())
        })?;
        let (code, width) = self.codes[EOF];
        bits.put(dst, code, width)?;
        bits.finish(dst)?;
        Ok(())
    }
}

#[test]
fn skewed_tree_is_rebalanced_without_losing_symbols() {
    let mut freq = [0; 257];
    for (i, f) in freq[..21].iter_mut().enumerate() {
        *f = 1 << i;
    }
    freq[EOF] = 1;
    assert!(Tree::try_build(&freq, &freq).is_none());
    let tree = Tree::build(freq);
    let mut cost = 0;
    for (&n, &(_, len)) in freq.iter().zip(&tree.codes) {
        assert_eq!(n != 0, (1..=16).contains(&len));
        cost += n * u64::from(len);
    }
    assert_eq!(tree.size, 2 + 4 * 21 + cost.div_ceil(8));
}
