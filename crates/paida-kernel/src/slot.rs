//! Typed window- or tab-scoped state slots without exposing shell structs to features.
use std::{
    any::Any,
    marker::PhantomData,
    sync::{
        OnceLock,
        atomic::{AtomicUsize, Ordering},
    },
};

static NEXT_SLOT: AtomicUsize = AtomicUsize::new(0);

/// Stable process-wide handle identifying one typed entry inside [`StateSlots`].
pub struct Slot<T: 'static> {
    index: OnceLock<usize>,
    _marker: PhantomData<fn() -> T>,
}

impl<T: 'static> Default for Slot<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T: 'static> Slot<T> {
    pub const fn new() -> Self {
        Self {
            index: OnceLock::new(),
            _marker: PhantomData,
        }
    }

    fn id(&self) -> usize {
        *self
            .index
            .get_or_init(|| NEXT_SLOT.fetch_add(1, Ordering::Relaxed))
    }
}

/// Dense vector-backed storage keyed by [`Slot<T>`] handles.
#[derive(Default)]
pub struct StateSlots {
    entries: Vec<Option<Box<dyn Any>>>,
}

impl StateSlots {
    pub const fn new() -> Self {
        Self {
            entries: Vec::new(),
        }
    }

    /// Inserts or replaces the value stored in `slot`.
    pub fn insert<T: 'static>(&mut self, slot: &Slot<T>, value: T) {
        let index = slot.id();
        if self.entries.len() <= index {
            self.entries.resize_with(index + 1, || None);
        }
        self.entries[index] = Some(Box::new(value));
    }

    /// Returns a shared reference if `slot` has been populated with `T`.
    pub fn get<T: 'static>(&self, slot: &Slot<T>) -> Option<&T> {
        let index = *slot.index.get()?;
        self.entries.get(index)?.as_deref()?.downcast_ref::<T>()
    }

    /// Returns a mutable reference if `slot` has been populated with `T`.
    pub fn get_mut<T: 'static>(&mut self, slot: &Slot<T>) -> Option<&mut T> {
        let index = *slot.index.get()?;
        self.entries
            .get_mut(index)?
            .as_deref_mut()?
            .downcast_mut::<T>()
    }

    /// Returns a mutable reference, initializing the slot with `T::default()` on first access.
    pub fn get_or_default<T: Default + 'static>(&mut self, slot: &Slot<T>) -> &mut T {
        let index = slot.id();
        if self.entries.len() <= index {
            self.entries.resize_with(index + 1, || None);
        }
        let entry = self.entries[index].get_or_insert_with(|| Box::new(T::default()));
        entry
            .downcast_mut::<T>()
            .expect("slot handle always matches its stored type")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug, Default, PartialEq, Eq)]
    struct Counter(usize);

    static SLOT_A: Slot<Counter> = Slot::new();
    static SLOT_B: Slot<&'static str> = Slot::new();

    #[test]
    fn slots_isolate_values_per_container() {
        let mut first = StateSlots::new();
        let mut second = StateSlots::new();

        assert_eq!(first.get(&SLOT_A), None);
        first.get_or_default(&SLOT_A).0 = 3;
        first.insert(&SLOT_B, "alpha");
        second.insert(&SLOT_A, Counter(9));

        assert_eq!(first.get(&SLOT_A), Some(&Counter(3)));
        assert_eq!(first.get(&SLOT_B), Some(&"alpha"));
        assert_eq!(second.get(&SLOT_A), Some(&Counter(9)));
        assert_eq!(second.get(&SLOT_B), None);

        if let Some(counter) = first.get_mut(&SLOT_A) {
            counter.0 += 1;
        }
        assert_eq!(first.get(&SLOT_A), Some(&Counter(4)));
        assert_eq!(second.get(&SLOT_A), Some(&Counter(9)));
    }
}
