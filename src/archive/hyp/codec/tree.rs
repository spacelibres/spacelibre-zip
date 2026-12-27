//! Hyper adaptive prefix codes. Nodes are ordered by descending weight.
//! The leading node at each weight gets the next increment.
use super::*;

#[derive(Clone, Copy)]
enum Item {
    Leaf(usize),
    Fork(usize),
}

struct Node {
    parent: usize,
    weight: usize,
    item: Item,
}

pub(super) struct Tree {
    nodes: Vec<Node>,
    leaves: Vec<usize>,
    first: Vec<usize>,
}

impl Tree {
    pub(super) fn new(symbols: usize) -> Result<Self> {
        let mut tree = Self {
            nodes: vec![Node {
                parent: 0,
                weight: 1,
                item: Item::Leaf(0),
            }],
            leaves: vec![0],
            first: vec![0; 4096],
        };
        for _ in 1..symbols {
            tree.insert()?;
        }
        Ok(tree)
    }

    fn attach(&mut self, at: usize, item: Item) {
        self.nodes[at].item = item;
        match item {
            Item::Leaf(s) => self.leaves[s] = at,
            Item::Fork(left) => {
                self.nodes[left].parent = at;
                self.nodes[left + 1].parent = at;
            }
        }
    }

    fn insert(&mut self) -> Result<()> {
        let left = self.nodes.len();
        let parent = left - 1;
        let old = self.nodes[parent].item;
        let weight = self.nodes[parent].weight;
        let symbol = self.leaves.len();
        self.leaves.push(left + 1);
        self.nodes.push(Node {
            parent,
            weight,
            item: old,
        });
        self.nodes.push(Node {
            parent,
            weight: 1,
            item: Item::Leaf(symbol),
        });
        self.attach(left, old);
        self.attach(parent, Item::Fork(left));
        self.bump(parent)
    }

    pub(super) fn promote(&mut self) -> Result<()> {
        self.insert()?;
        self.bump(self.nodes.len() - 1)
    }

    fn bump(&mut self, mut at: usize) -> Result<()> {
        loop {
            let weight = self.nodes[at].weight;
            if weight >= 4096 {
                return Ok(());
            }
            let head = self.first[weight];
            if head > at || self.nodes[head].weight != weight {
                return Err(Error::Changed);
            }
            self.first[weight] += 1;
            if head != at {
                let a = self.nodes[head].item;
                let b = self.nodes[at].item;
                self.attach(head, b);
                self.attach(at, a);
            }
            self.nodes[head].weight += 1;
            if head == 0 {
                return Ok(());
            }
            at = self.nodes[head].parent;
        }
    }

    pub(super) fn emit(&mut self, symbol: usize, writer: &mut Output) -> Result<()> {
        let leaf = *self.leaves.get(symbol).ok_or(Error::Changed)?;
        let mut at = leaf;
        let mut path = 0u64;
        let mut depth = 0;
        while at != 0 {
            if depth == 64 {
                return Err(Error::Limit);
            }
            path = path * 2 + u64::from(at.is_multiple_of(2));
            depth += 1;
            at = self.nodes[at].parent;
        }
        while depth > 0 {
            let n = depth.min(16);
            writer.put(path as u16 & (u16::MAX >> (16 - n)), n)?;
            path >>= n;
            depth -= n;
        }
        self.bump(leaf)
    }

    pub(super) fn symbol(&mut self, input: &mut Input<'_>) -> Result<usize> {
        let mut at = 0;
        for _ in 0..=64 {
            match self.nodes[at].item {
                Item::Leaf(s) => {
                    self.bump(at)?;
                    return Ok(s);
                }
                Item::Fork(left) => at = left + input.get(1)?,
            }
        }
        Err(Error::Limit)
    }
}
