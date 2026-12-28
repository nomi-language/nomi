//! The work a walk has left, which is one value for most of them.

/// A stack that holds its top in itself, so that one of a single element
/// allocates nothing.
pub(crate) struct Stack<T> {
    top: Option<T>,
    below: Vec<T>,
}

impl<T> Default for Stack<T> {
    fn default() -> Stack<T> {
        Stack {
            top: None,
            below: Vec::new(),
        }
    }
}

impl<T> Stack<T> {
    pub(crate) fn of(item: T) -> Stack<T> {
        Stack {
            top: Some(item),
            below: Vec::new(),
        }
    }

    #[inline]
    pub(crate) fn push(&mut self, item: T) {
        self.below.extend(self.top.replace(item));
    }

    #[inline]
    pub(crate) fn pop(&mut self) -> Option<T> {
        self.top.take().or_else(|| self.below.pop())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_last_in_is_the_first_out() {
        let mut stack = Stack::of(1);
        stack.push(2);
        assert_eq!(stack.pop(), Some(2));
        stack.push(3);
        stack.push(4);
        let rest = std::iter::from_fn(|| stack.pop());
        assert_eq!(rest.collect::<Vec<_>>(), [4, 3, 1]);
    }

    #[test]
    fn one_element_takes_no_memory_of_its_own() {
        let mut stack = Stack::default();
        for n in 0..3 {
            stack.push(n);
            stack.pop();
        }
        assert_eq!(stack.below.capacity(), 0);
    }
}
