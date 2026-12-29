//! Resource limits for the codec.

/// The hard ceiling on nesting depth, whatever [`Limits::max_depth`] says.
///
/// Every recursive walker of the module (the encoder, the decoder and
/// `validate`, the path operations, the typed serializer and both typed
/// deserializers) bounds its recursion by `min(max_depth,
/// MAX_DEPTH_CEILING)`, so a `Limits` with a huge `max_depth` still returns
/// [`DepthExceeded`](crate::bson::BsonError::DepthExceeded) for deeper input
/// instead of overflowing the stack. 128 levels stay within the default
/// thread stacks of native targets and `wasm32-unknown-unknown`.
///
/// # Examples
///
/// ```
/// use pawells_core::bson::{Limits, MAX_DEPTH_CEILING};
///
/// let unbounded = Limits::default().with_max_depth(usize::MAX);
/// assert_eq!(unbounded.effective_max_depth(), MAX_DEPTH_CEILING);
/// ```
pub const MAX_DEPTH_CEILING: usize = 128;

/// Bounds on the size, depth and element count of a document.
///
/// The decoder and encoder check the same limits, so a document that encodes
/// under some limits decodes under them. The root document is level 1:
/// `max_depth = 1` allows a document of scalars only. A `max_depth` above
/// [`MAX_DEPTH_CEILING`] is clamped to the ceiling (see
/// [`Limits::effective_max_depth`]), so recursion never goes deeper than the
/// ceiling.
///
/// # Examples
///
/// ```
/// use pawells_core::bson::Limits;
///
/// let limits = Limits::default();
/// assert_eq!((limits.max_bytes, limits.max_depth), (1024 * 1024, 32));
/// let tight = Limits::default().with_max_bytes(512);
/// assert_eq!(tight.max_depth, 32);
/// ```
///
/// The struct is `#[non_exhaustive]`: build it from [`Limits::default`] and
/// the `with_*` methods, not with a struct literal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct Limits {
    /// Largest accepted or produced document, in bytes. Default 1 MiB.
    pub max_bytes: usize,
    /// Deepest accepted nesting, counting the root document as level 1.
    /// Default 32. Values above [`MAX_DEPTH_CEILING`] act as the ceiling.
    pub max_depth: usize,
    /// Largest number of elements (every value of every document and array,
    /// containers included). Default 65 536.
    pub max_elements: usize,
}

impl Limits {
    /// The default limits as a constant: 1 MiB, depth 32, 65 536 elements.
    /// [`Limits::default`] returns the same value.
    ///
    /// ```
    /// use pawells_core::bson::Limits;
    ///
    /// assert_eq!(Limits::DEFAULT, Limits::default());
    /// ```
    pub const DEFAULT: Self = Self {
        max_bytes: 1024 * 1024,
        max_depth: 32,
        max_elements: 65_536,
    };

    /// Returns the limits with `max_bytes` replaced.
    ///
    /// # Examples
    ///
    /// ```
    /// use pawells_core::bson::Limits;
    ///
    /// assert_eq!(Limits::default().with_max_bytes(64).max_bytes, 64);
    /// ```
    #[must_use]
    pub const fn with_max_bytes(mut self, max_bytes: usize) -> Self {
        self.max_bytes = max_bytes;
        self
    }

    /// Returns the limits with `max_depth` replaced.
    ///
    /// # Examples
    ///
    /// ```
    /// use pawells_core::bson::Limits;
    ///
    /// assert_eq!(Limits::default().with_max_depth(4).max_depth, 4);
    /// ```
    #[must_use]
    pub const fn with_max_depth(mut self, max_depth: usize) -> Self {
        self.max_depth = max_depth;
        self
    }

    /// Returns the limits with `max_elements` replaced.
    ///
    /// # Examples
    ///
    /// ```
    /// use pawells_core::bson::Limits;
    ///
    /// assert_eq!(Limits::default().with_max_elements(8).max_elements, 8);
    /// ```
    #[must_use]
    pub const fn with_max_elements(mut self, max_elements: usize) -> Self {
        self.max_elements = max_elements;
        self
    }

    /// The depth bound every walker applies: `min(max_depth,
    /// MAX_DEPTH_CEILING)`.
    ///
    /// # Examples
    ///
    /// ```
    /// use pawells_core::bson::{Limits, MAX_DEPTH_CEILING};
    ///
    /// assert_eq!(Limits::default().effective_max_depth(), 32);
    /// let deep = Limits::default().with_max_depth(MAX_DEPTH_CEILING + 1);
    /// assert_eq!(deep.effective_max_depth(), MAX_DEPTH_CEILING);
    /// ```
    #[must_use]
    pub const fn effective_max_depth(&self) -> usize {
        if self.max_depth < MAX_DEPTH_CEILING {
            self.max_depth
        } else {
            MAX_DEPTH_CEILING
        }
    }
}

impl Default for Limits {
    fn default() -> Self {
        Self::DEFAULT
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn effective_depth_is_clamped_to_the_ceiling() {
        let with = |max_depth| Limits {
            max_depth,
            ..Limits::default()
        };
        assert_eq!(with(0).effective_max_depth(), 0);
        assert_eq!(with(32).effective_max_depth(), 32);
        assert_eq!(
            with(MAX_DEPTH_CEILING).effective_max_depth(),
            MAX_DEPTH_CEILING
        );
        assert_eq!(
            with(MAX_DEPTH_CEILING + 1).effective_max_depth(),
            MAX_DEPTH_CEILING
        );
        assert_eq!(with(usize::MAX).effective_max_depth(), MAX_DEPTH_CEILING);
    }
}
