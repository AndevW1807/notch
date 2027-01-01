use std::collections::VecDeque;

use notch_core::{HimnosItem, HimnosRepeat};
use rand::seq::SliceRandom;

/// Máximo de canciones que se envían juntas a Spotify.
const MAX_BATCH: usize = 100;

/// Cola local: la lista elegida más las canciones añadidas a mano.
#[derive(Debug, Default)]
pub struct Queue {
    original: Vec<HimnosItem>,
    order: Vec<usize>,
    cursor: usize,
    added: VecDeque<HimnosItem>,
    shuffle: bool,
    repeat: HimnosRepeat,
}

impl Queue {
    pub fn start(&mut self, items: Vec<HimnosItem>, index: usize) -> Option<HimnosItem> {
        if index >= items.len() {
            return None;
        }
        self.order = (0..items.len()).collect();
        self.original = items;
        self.cursor = index;
        if self.shuffle {
            self.shuffle_after_current();
        }
        self.current().cloned()
    }

    pub fn clear(&mut self) {
        self.original.clear();
        self.order.clear();
        self.added.clear();
        self.cursor = 0;
    }

    pub fn is_empty(&self) -> bool {
        self.order.is_empty()
    }

    pub fn current(&self) -> Option<&HimnosItem> {
        self.order
            .get(self.cursor)
            .and_then(|&index| self.original.get(index))
    }

    pub fn enqueue(&mut self, item: HimnosItem) {
        self.added.push_back(item);
    }

    /// Avanza al terminar una canción.
    pub fn advance(&mut self) -> Option<HimnosItem> {
        if self.repeat == HimnosRepeat::One
            && let Some(current) = self.current()
        {
            return Some(current.clone());
        }
        self.skip()
    }

    /// Salta a la siguiente canción aunque se esté repitiendo una sola.
    pub fn skip(&mut self) -> Option<HimnosItem> {
        if let Some(item) = self.added.pop_front() {
            return Some(item);
        }
        if self.cursor + 1 < self.order.len() {
            self.cursor += 1;
        } else if self.repeat != HimnosRepeat::Off && !self.order.is_empty() {
            self.cursor = 0;
        } else {
            return None;
        }
        self.current().cloned()
    }

    pub fn previous(&mut self) -> Option<HimnosItem> {
        if self.cursor > 0 {
            self.cursor -= 1;
        } else if self.repeat == HimnosRepeat::All && !self.order.is_empty() {
            self.cursor = self.order.len() - 1;
        } else {
            return None;
        }
        self.current().cloned()
    }

    /// Salta a una posición de `upcoming`.
    pub fn jump(&mut self, index: usize) -> Option<HimnosItem> {
        if index < self.added.len() {
            self.added.drain(..index);
            return self.added.pop_front();
        }
        let steps = index - self.added.len() + 1;
        if steps >= self.order.len()
            || (self.cursor + steps >= self.order.len() && self.repeat != HimnosRepeat::All)
        {
            return None;
        }
        self.added.clear();
        self.cursor = (self.cursor + steps) % self.order.len();
        self.current().cloned()
    }

    /// Sigue la canción que Spotify dice estar reproduciendo.
    pub fn follow(&mut self, uri: &str) {
        if self.current().is_some_and(|item| item.uri == uri) {
            return;
        }
        if let Some(position) = self.added.iter().position(|item| item.uri == uri) {
            self.added.drain(..=position);
            return;
        }
        let len = self.order.len();
        if let Some(position) = (1..len)
            .map(|step| (self.cursor + step) % len)
            .find(|&position| self.original[self.order[position]].uri == uri)
        {
            self.cursor = position;
        }
    }

    pub fn upcoming(&self, limit: usize) -> Vec<HimnosItem> {
        let len = self.order.len();
        let rest = if self.repeat == HimnosRepeat::All {
            len.saturating_sub(1)
        } else {
            len.saturating_sub(self.cursor + 1)
        };
        let following =
            (1..=rest).map(|step| &self.original[self.order[(self.cursor + step) % len]]);
        self.added
            .iter()
            .chain(following)
            .take(limit)
            .cloned()
            .collect()
    }

    /// Lista ordenada y posición inicial para entregar a Spotify.
    pub fn batch(&self) -> (Vec<String>, usize) {
        let start = if self.order.len() > MAX_BATCH {
            self.cursor.min(self.order.len() - MAX_BATCH)
        } else {
            0
        };
        let uris = self
            .order
            .iter()
            .skip(start)
            .take(MAX_BATCH)
            .map(|&index| self.original[index].uri.clone())
            .collect();
        (uris, self.cursor - start)
    }

    pub fn shuffle(&self) -> bool {
        self.shuffle
    }

    pub fn set_shuffle(&mut self, shuffle: bool) {
        if self.shuffle == shuffle {
            return;
        }
        self.shuffle = shuffle;
        if self.order.is_empty() {
            return;
        }
        if shuffle {
            self.shuffle_after_current();
        } else {
            self.cursor = self.order[self.cursor];
            self.order = (0..self.original.len()).collect();
        }
    }

    pub fn repeat(&self) -> HimnosRepeat {
        self.repeat
    }

    pub fn set_repeat(&mut self, repeat: HimnosRepeat) {
        self.repeat = repeat;
    }

    fn shuffle_after_current(&mut self) {
        self.order.swap(0, self.cursor);
        self.cursor = 0;
        self.order[1..].shuffle(&mut rand::rng());
    }
}

pub fn next_repeat(repeat: HimnosRepeat) -> HimnosRepeat {
    match repeat {
        HimnosRepeat::Off => HimnosRepeat::All,
        HimnosRepeat::All => HimnosRepeat::One,
        HimnosRepeat::One => HimnosRepeat::Off,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(id: &str) -> HimnosItem {
        HimnosItem {
            uri: id.into(),
            ..HimnosItem::default()
        }
    }

    fn queue(len: usize, index: usize) -> Queue {
        let mut queue = Queue::default();
        queue.start((0..len).map(|i| item(&i.to_string())).collect(), index);
        queue
    }

    fn uri(item: Option<HimnosItem>) -> String {
        item.unwrap().uri
    }

    #[test]
    fn plays_in_order_with_added_items_first() {
        let mut queue = queue(3, 1);
        queue.enqueue(item("x"));
        assert_eq!(queue.upcoming(10), vec![item("x"), item("2")]);
        assert_eq!(uri(queue.advance()), "x");
        assert_eq!(uri(queue.advance()), "2");
        assert_eq!(queue.advance(), None);
        assert_eq!(uri(queue.previous()), "1");
        assert!(queue.start(vec![], 0).is_none());
    }

    #[test]
    fn shuffle_keeps_current_and_restores_order() {
        let mut queue = queue(20, 7);
        queue.set_shuffle(true);
        assert_eq!(queue.current().unwrap().uri, "7");
        let (mut uris, offset) = queue.batch();
        assert_eq!((uris[0].as_str(), offset), ("7", 0));
        uris.sort();
        uris.dedup();
        assert_eq!(uris.len(), 20);

        let next = uri(queue.skip());
        queue.set_shuffle(false);
        assert_eq!(queue.current().unwrap().uri, next);
        assert_eq!(queue.batch().1.to_string(), next);
    }

    #[test]
    fn repeat_modes() {
        let mut queue = queue(2, 1);
        queue.set_repeat(HimnosRepeat::All);
        assert_eq!(queue.upcoming(10), vec![item("0")]);
        assert_eq!(uri(queue.advance()), "0");
        assert_eq!(uri(queue.previous()), "1");

        queue.set_repeat(HimnosRepeat::One);
        assert_eq!(uri(queue.advance()), "1");
        assert_eq!(uri(queue.skip()), "0");

        assert_eq!(next_repeat(HimnosRepeat::Off), HimnosRepeat::All);
        assert_eq!(next_repeat(HimnosRepeat::All), HimnosRepeat::One);
        assert_eq!(next_repeat(HimnosRepeat::One), HimnosRepeat::Off);
    }

    #[test]
    fn jumps_and_follows() {
        let mut queue = queue(5, 0);
        queue.enqueue(item("x"));
        assert_eq!(uri(queue.jump(2)), "2");
        assert_eq!(queue.jump(9), None);
        queue.follow("4");
        assert_eq!(queue.current().unwrap().uri, "4");
    }

    #[test]
    fn long_lists_are_trimmed_around_the_current_item() {
        let queue = queue(250, 120);
        let (uris, offset) = queue.batch();
        assert_eq!(uris.len(), MAX_BATCH);
        assert_eq!(uris[offset], "120");
    }
}
