use parking_lot::{RwLock, RwLockReadGuard, RwLockWriteGuard};
use rand::Rng;

pub struct SafeIdPool {
    ids: RwLock<Vec<u32>>,
}

impl SafeIdPool {
    pub fn new() -> Self {
        Self {
            ids: RwLock::new(Vec::new()),
        }
    }

    pub fn add(&self, id: u32) {
        self.ids.write().push(id);
    }

    pub fn len(&self) -> usize {
        self.ids.read().len()
    }

    pub fn get_random_newest(&self, limit: usize, rng: &mut impl Rng) -> Option<u32> {
        let ids = self.ids.read();
        let n = ids.len();
        if n == 0 {
            return None;
        }
        let start = n.saturating_sub(limit);
        let idx = start + rng.random_range(0..(n - start));
        Some(ids[idx])
    }

    pub fn remove_oldest(&self) -> Option<u32> {
        let mut ids = self.ids.write();
        if ids.is_empty() {
            None
        } else {
            Some(ids.remove(0))
        }
    }
}

impl Default for SafeIdPool {
    fn default() -> Self {
        Self::new()
    }
}

#[allow(dead_code)]
type IdReadGuard<'a> = RwLockReadGuard<'a, Vec<u32>>;
#[allow(dead_code)]
type IdWriteGuard<'a> = RwLockWriteGuard<'a, Vec<u32>>;
