//! Depth, element and (on the write side) byte accounting for the tree-based
//! serde paths.

use crate::bson::{BsonError, Limits};

/// Counts container levels and elements against [`Limits`].
///
/// Errors carry no offset (`None`) because no byte position exists on these
/// paths. The depth bound is [`Limits::effective_max_depth`], so the
/// recursion of the serializer and the tree deserializer never goes beyond
/// [`crate::bson::MAX_DEPTH_CEILING`].
#[derive(Debug, Clone, Copy)]
pub(crate) struct Budget {
    max_depth: usize,
    max_elements: usize,
    max_bytes: usize,
    depth: usize,
    elements: usize,
    bytes: usize,
    /// Calls of [`Budget::enter`], to tell whether a reader opened a
    /// container it was handed.
    entered: usize,
    /// Set by a budget error or [`Budget::taint`]: some part of the input
    /// may have been left uncounted, so the tree read paths count the whole
    /// value again before they return.
    tainted: bool,
}

impl Budget {
    /// A fresh budget; the root container is level 1 once entered.
    pub(crate) fn new(limits: &Limits) -> Self {
        Self {
            max_depth: limits.effective_max_depth(),
            max_elements: limits.max_elements,
            max_bytes: limits.max_bytes,
            depth: 0,
            elements: 0,
            bytes: 0,
            entered: 0,
            tainted: false,
        }
    }

    /// Enters a container.
    ///
    /// # Errors
    ///
    /// `DepthExceeded` when the new level is beyond `max_depth`.
    pub(crate) fn enter(&mut self) -> Result<(), BsonError> {
        self.entered = self.entered.saturating_add(1);
        let Some(next) = self.depth.checked_add(1).filter(|&n| n <= self.max_depth) else {
            self.tainted = true;
            return Err(BsonError::DepthExceeded { offset: None });
        };
        self.depth = next;
        Ok(())
    }

    /// How many times [`Budget::enter`] was called.
    pub(crate) fn entered(&self) -> usize {
        self.entered
    }

    /// Records that a read failed, so part of the input may be uncounted.
    pub(crate) fn taint(&mut self) {
        self.tainted = true;
    }

    /// Whether a budget error or [`Budget::taint`] happened.
    pub(crate) fn tainted(&self) -> bool {
        self.tainted
    }

    /// Leaves the innermost container.
    pub(crate) fn leave(&mut self) {
        self.depth = self.depth.saturating_sub(1);
    }

    /// Counts one value placed in a document or array (containers included,
    /// the root not).
    ///
    /// # Errors
    ///
    /// `SizeExceeded` when the count goes beyond `max_elements`.
    pub(crate) fn element(&mut self) -> Result<(), BsonError> {
        let Some(next) = self
            .elements
            .checked_add(1)
            .filter(|&n| n <= self.max_elements)
        else {
            self.tainted = true;
            return Err(BsonError::SizeExceeded { offset: None });
        };
        self.elements = next;
        Ok(())
    }

    /// Adds `count` bytes to the running estimate of the encoded size.
    ///
    /// The serializer adds a lower bound of what each value will occupy in
    /// the encoded output, so an estimate above `max_bytes` means the encoder
    /// would reject the result anyway; the check only fails earlier, before
    /// the payload is copied. The tree deserializer never calls it.
    ///
    /// # Errors
    ///
    /// `SizeExceeded` when the estimate goes beyond `max_bytes`.
    pub(crate) fn bytes(&mut self, count: usize) -> Result<(), BsonError> {
        let next = self.bytes.saturating_add(count);
        if next > self.max_bytes {
            return Err(BsonError::SizeExceeded { offset: None });
        }
        self.bytes = next;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn depth_boundary_is_32_ok_33_rejected() {
        let mut budget = Budget::new(&Limits::default());
        for _ in 0..32 {
            assert_eq!(budget.enter(), Ok(()));
        }
        assert_eq!(
            budget.enter(),
            Err(BsonError::DepthExceeded { offset: None })
        );
        budget.leave();
        assert_eq!(budget.enter(), Ok(()));
    }

    #[test]
    fn leave_below_zero_is_harmless() {
        let mut budget = Budget::new(&Limits::default());
        budget.leave();
        assert_eq!(budget.enter(), Ok(()));
    }

    #[test]
    fn element_boundary() {
        let limits = Limits {
            max_elements: 3,
            ..Limits::default()
        };
        let mut budget = Budget::new(&limits);
        for _ in 0..3 {
            assert_eq!(budget.element(), Ok(()));
        }
        assert_eq!(
            budget.element(),
            Err(BsonError::SizeExceeded { offset: None })
        );
    }

    #[test]
    fn depth_is_clamped_to_the_ceiling() {
        let mut budget = Budget::new(&Limits {
            max_depth: usize::MAX,
            ..Limits::default()
        });
        for _ in 0..crate::bson::MAX_DEPTH_CEILING {
            assert_eq!(budget.enter(), Ok(()));
        }
        assert_eq!(
            budget.enter(),
            Err(BsonError::DepthExceeded { offset: None })
        );
    }

    #[test]
    fn byte_boundary() {
        let limits = Limits {
            max_bytes: 10,
            ..Limits::default()
        };
        let mut budget = Budget::new(&limits);
        assert_eq!(budget.bytes(5), Ok(()));
        assert_eq!(budget.bytes(5), Ok(()));
        assert_eq!(
            budget.bytes(1),
            Err(BsonError::SizeExceeded { offset: None })
        );
        assert_eq!(
            Budget::new(&limits).bytes(usize::MAX),
            Err(BsonError::SizeExceeded { offset: None })
        );
    }

    #[test]
    fn max_depth_one_allows_only_the_root() {
        let limits = Limits {
            max_depth: 1,
            ..Limits::default()
        };
        let mut budget = Budget::new(&limits);
        assert_eq!(budget.enter(), Ok(()));
        assert_eq!(
            budget.enter(),
            Err(BsonError::DepthExceeded { offset: None })
        );
    }
}
