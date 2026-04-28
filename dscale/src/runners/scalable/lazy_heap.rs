use std::{collections::BinaryHeap, hash::Hash};

use rustc_hash::FxHashMap;

pub struct LazyHeap<T: Ord + Hash + Eq + Clone> {
    heap: BinaryHeap<T>,
    tombstones: FxHashMap<T, ()>,
}

impl<T: Ord + Hash + Eq + Clone> LazyHeap<T> {
    pub fn new() -> Self {
        LazyHeap {
            heap: BinaryHeap::new(),
            tombstones: FxHashMap::default(),
        }
    }

    pub fn push(&mut self, item: T) {
        self.heap.push(item);
    }

    pub fn remove(&mut self, item: &T) {
        *self.tombstones.entry(item.clone()).or_insert(());
    }

    pub fn peek(&mut self) -> Option<&T> {
        self.evict_tombstones();
        self.heap.peek()
    }

    fn evict_tombstones(&mut self) {
        loop {
            match self.heap.peek() {
                None => break,
                Some(top) => match self.tombstones.remove(&top) {
                    Some(_) => {
                        self.heap.pop();
                    }
                    _ => break,
                },
            }
        }
    }
}
