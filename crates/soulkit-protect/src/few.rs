//! A short list that needs memory of its own only when it grows long.

/// A list whose first `N` entries lie in the list itself.
#[derive(Clone, Debug)]
pub struct Few<T, const N: usize> {
    first: [T; N],
    len: usize,
    /// All entries, as soon as there are more than `N`.
    all: Vec<T>,
}

impl<T: Copy + Default, const N: usize> Default for Few<T, N> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T: Copy + Default, const N: usize> Few<T, N> {
    /// An empty list.
    #[inline]
    pub fn new() -> Self {
        Self::filled(T::default())
    }
}

impl<T: Copy, const N: usize> Few<T, N> {
    /// An empty list of something without a default. The filler never shows up.
    #[inline]
    pub const fn filled(filler: T) -> Self {
        Self {
            first: [filler; N],
            len: 0,
            all: Vec::new(),
        }
    }

    /// Appends an entry.
    #[inline]
    pub fn push(&mut self, entry: T) {
        if let Some(place) = self.first.get_mut(self.len) {
            *place = entry;
            self.len += 1;
        } else {
            self.spill(entry);
        }
    }

    #[cold]
    fn spill(&mut self, entry: T) {
        if self.all.is_empty() {
            self.all.extend(self.first);
        }
        self.all.push(entry);
    }

    /// All entries.
    #[inline]
    pub fn as_slice(&self) -> &[T] {
        if self.all.is_empty() {
            &self.first[..self.len]
        } else {
            &self.all
        }
    }

    /// All entries, to change them.
    #[inline]
    pub fn as_mut_slice(&mut self) -> &mut [T] {
        if self.all.is_empty() {
            &mut self.first[..self.len]
        } else {
            &mut self.all
        }
    }

    /// Whether there is no entry.
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_goes_on_behind_its_first_entries() {
        let mut few = Few::<u8, 3>::new();
        assert!(few.is_empty());
        for n in 0..5 {
            few.push(n);
            assert_eq!(few.as_slice(), (0..=n).collect::<Vec<_>>());
            assert_eq!(few.all.is_empty(), n < 3);
        }
        few.as_mut_slice().reverse();
        assert_eq!(few.as_slice(), [4, 3, 2, 1, 0]);
    }
}
