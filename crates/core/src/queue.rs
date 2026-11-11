use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq)]
pub enum Change {
    Saved(bool),
    Liked(bool),
    Position(f32),
    Seen,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq)]
pub struct Entry {
    pub id: u64,
    pub change: Change,
    pub attempts: u8,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct Queue(pub Vec<Entry>);

impl Queue {
    pub fn push(&mut self, id: u64, change: Change) {
        let same_kind = |entry: &Entry| {
            entry.id == id
                && std::mem::discriminant(&entry.change) == std::mem::discriminant(&change)
        };
        if let Some(index) = self.0.iter().position(same_kind) {
            let old = self.0[index];
            if old.attempts == 0
                && matches!((old.change, change),
                (Change::Saved(a), Change::Saved(b)) | (Change::Liked(a), Change::Liked(b)) if a != b)
            {
                self.0.remove(index);
            } else {
                self.0[index] = Entry {
                    id,
                    change,
                    attempts: 0,
                };
            }
        } else {
            self.0.push(Entry {
                id,
                change,
                attempts: 0,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Change, Queue};

    #[test]
    fn cancels_opposite_actions_and_keeps_latest_position() {
        let mut queue = Queue::default();
        queue.push(10, Change::Saved(true));
        queue.push(12, Change::Saved(true));
        queue.push(10, Change::Saved(false));
        queue.push(12, Change::Position(0.2));
        queue.push(12, Change::Position(0.4));
        assert_eq!(queue.0.len(), 2);
        assert_eq!(queue.0[0].id, 12);
        assert_eq!(queue.0[1].change, Change::Position(0.4));
    }
}
