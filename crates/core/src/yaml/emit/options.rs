//! [`EmitOptions`].

use crate::yaml::limits::Limits;

const MIN_INDENT: usize = 2;
const MAX_INDENT: usize = 8;

/// Options for emitting.
///
/// The defaults are an indentation step of 2, literal block scalars allowed
/// and default [`Limits`]. There is no option for flow style, line width, the
/// final line break, the line-break style or YAML 1.1 quoting.
///
/// # Examples
///
/// ```
/// use pawells_core::yaml::{EmitOptions, Limits};
///
/// let options = EmitOptions::new()
///     .with_indent(4)
///     .with_block_scalars(false)
///     .with_limits(Limits::new().with_max_depth(16));
/// assert_eq!(options.indent(), 4);
/// assert!(!options.block_scalars());
/// assert_eq!(options.limits().max_depth(), 16);
/// assert_eq!(EmitOptions::new().with_indent(0).indent(), 2);
/// assert_eq!(EmitOptions::new().with_indent(100).indent(), 8);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct EmitOptions {
    indent: usize,
    block_scalars: bool,
    limits: Limits,
}

impl EmitOptions {
    /// Creates the default options.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            indent: MIN_INDENT,
            block_scalars: true,
            limits: Limits::new(),
        }
    }

    /// Returns the options with `columns` as the width of one nesting step,
    /// clamped to `2..=8`.
    ///
    /// The step places a collection under its key, and literal block content
    /// under its key, after `- ` or an explicit `: `, or at the root. A
    /// collection that follows `- `, `? ` or `: ` is always placed two columns
    /// past the indicator.
    #[must_use]
    pub const fn with_indent(mut self, columns: usize) -> Self {
        self.indent = if columns < MIN_INDENT {
            MIN_INDENT
        } else if columns > MAX_INDENT {
            MAX_INDENT
        } else {
            columns
        };
        self
    }

    /// Returns the options with literal block scalars allowed (`true`) or
    /// never written (`false`).
    #[must_use]
    pub const fn with_block_scalars(mut self, enabled: bool) -> Self {
        self.block_scalars = enabled;
        self
    }

    /// Returns the options with the given budgets.
    ///
    /// The limits on documents, nodes, depth, scalar bytes (written tags
    /// included) and bytes (of the output) apply; the anchor and tag directive
    /// limits are not used.
    #[must_use]
    pub const fn with_limits(mut self, limits: Limits) -> Self {
        self.limits = limits;
        self
    }

    /// Returns the width of one nesting step, in columns.
    #[must_use]
    pub const fn indent(&self) -> usize {
        self.indent
    }

    /// Returns whether literal block scalars may be written.
    #[must_use]
    pub const fn block_scalars(&self) -> bool {
        self.block_scalars
    }

    /// Returns the budgets.
    #[must_use]
    pub const fn limits(&self) -> &Limits {
        &self.limits
    }
}

impl Default for EmitOptions {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::{EmitOptions, Limits};

    #[test]
    fn defaults() {
        let options = EmitOptions::new();
        assert_eq!(options, EmitOptions::default());
        assert_eq!(options.indent(), 2);
        assert!(options.block_scalars());
        assert_eq!(options.limits(), &Limits::new());
    }

    #[test]
    fn indent_is_clamped() {
        let table = [
            (0, 2),
            (1, 2),
            (2, 2),
            (5, 5),
            (8, 8),
            (9, 8),
            (usize::MAX, 8),
        ];
        for (asked, got) in table {
            assert_eq!(EmitOptions::new().with_indent(asked).indent(), got);
        }
    }
}
