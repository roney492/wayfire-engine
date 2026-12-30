//! A list that several have as one: what bends a body is the same for all who are that body in other colours.

use std::ops::{Deref, DerefMut};
use std::rc::Rc;

/// Read as the `Vec` it is; whoever changes one that others have too gets one of their own first.
pub(crate) struct Shared<T>(Rc<Vec<T>>);

impl<T> Shared<T> {
    /// Its bytes, and where they are, for what is had by several to be counted once.
    pub(crate) fn held(&self) -> (usize, usize) {
        (Rc::as_ptr(&self.0) as usize, size_of_val(&self.0[..]))
    }

    /// Let go of room it does not need, if it is nobody else's: they had it done to theirs.
    pub(crate) fn fit(&mut self) {
        if let Some(own) = Rc::get_mut(&mut self.0) {
            own.shrink_to_fit();
        }
    }
}

impl<T> Default for Shared<T> {
    fn default() -> Self {
        Shared(Rc::default())
    }
}

impl<T> Clone for Shared<T> {
    fn clone(&self) -> Self {
        Shared(self.0.clone())
    }
}

impl<T> From<Vec<T>> for Shared<T> {
    fn from(list: Vec<T>) -> Self {
        Shared(Rc::new(list))
    }
}

impl<T> FromIterator<T> for Shared<T> {
    fn from_iter<I: IntoIterator<Item = T>>(all: I) -> Self {
        Vec::from_iter(all).into()
    }
}

impl<T> Deref for Shared<T> {
    type Target = Vec<T>;

    fn deref(&self) -> &Vec<T> {
        &self.0
    }
}

impl<T: Clone> DerefMut for Shared<T> {
    fn deref_mut(&mut self) -> &mut Vec<T> {
        Rc::make_mut(&mut self.0)
    }
}

impl<'a, T> IntoIterator for &'a Shared<T> {
    type Item = &'a T;
    type IntoIter = std::slice::Iter<'a, T>;

    fn into_iter(self) -> Self::IntoIter {
        self.0.iter()
    }
}

impl<'a, T: Clone> IntoIterator for &'a mut Shared<T> {
    type Item = &'a mut T;
    type IntoIter = std::slice::IterMut<'a, T>;

    fn into_iter(self) -> Self::IntoIter {
        self.iter_mut()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shared_list_is_there_once_until_one_of_them_is_changed() {
        let mut one: Shared<u32> = vec![1, 2, 3].into();
        let mut other = one.clone();
        one.fit();
        assert_eq!(one.held(), other.held());
        other.push(4);
        assert!(one.held().0 != other.held().0 && one.len() == 3 && other.len() == 4);
    }
}
