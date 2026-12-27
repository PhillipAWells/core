//! Semantic version parsing, requirement matching and precedence comparison.
//!
//! The functions take and return plain strings and owned data, so callers never see the
//! parser's own types. Versions follow Semantic Versioning 2.0.0 and requirements follow the
//! Cargo requirement syntax (`^`, `~`, `=`, `>`, `>=`, `<`, `<=`, `*` wildcards and comma
//! separated lists). A pre-release version matches a requirement only when a comparator of
//! that requirement names a pre-release of the same `major.minor.patch`.
//!
//! Input is limited to [`MAX_LEN`] bytes and must not carry leading or trailing whitespace.
//! Errors are value-free: they never echo the input.
//!
//! ```
//! use std::cmp::Ordering;
//! use pawells_common::version;
//!
//! let parts = version::parse("1.2.3-rc.1+build.5")?;
//! assert_eq!((parts.major, parts.minor, parts.patch), (1, 2, 3));
//! assert_eq!(parts.pre, "rc.1");
//! assert_eq!(parts.build, "build.5");
//!
//! assert!(version::satisfies("1.4.0", "^1.2")?);
//! assert!(!version::satisfies("2.0.0", "^1.2")?);
//! assert_eq!(version::compare("1.0.0-alpha", "1.0.0")?, Ordering::Less);
//! assert_eq!(version::compare("1.0.0+a", "1.0.0+b")?, Ordering::Equal);
//! # Ok::<(), pawells_common::version::VersionError>(())
//! ```

use core::cmp::Ordering;
use core::fmt;

use semver::{Version, VersionReq};

/// The longest accepted version or requirement string, in bytes.
pub const MAX_LEN: usize = 256;

/// Why a version or requirement was rejected. The input is never echoed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum VersionError {
    /// The input is empty.
    Empty,
    /// The input is longer than [`MAX_LEN`] bytes.
    TooLong,
    /// The input has leading or trailing whitespace.
    Whitespace,
    /// The input is not a valid semantic version.
    InvalidVersion,
    /// The input is not a valid version requirement.
    InvalidRequirement,
}

impl fmt::Display for VersionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Empty => "version input is empty",
            Self::TooLong => "version input is too long",
            Self::Whitespace => "version input has leading or trailing whitespace",
            Self::InvalidVersion => "invalid semantic version",
            Self::InvalidRequirement => "invalid version requirement",
        })
    }
}

impl std::error::Error for VersionError {}

/// The fields of a validated semantic version.
///
/// `pre` and `build` hold the dot-separated identifiers as written, without the leading `-` or
/// `+`, and are empty when absent. The struct is `#[non_exhaustive]`: it is produced by
/// [`parse`] and read through its fields.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct VersionParts {
    /// The major number.
    pub major: u64,
    /// The minor number.
    pub minor: u64,
    /// The patch number.
    pub patch: u64,
    /// The pre-release identifiers, or an empty string.
    pub pre: String,
    /// The build metadata identifiers, or an empty string.
    pub build: String,
}

impl fmt::Display for VersionParts {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)?;
        if !self.pre.is_empty() {
            write!(f, "-{}", self.pre)?;
        }
        if !self.build.is_empty() {
            write!(f, "+{}", self.build)?;
        }
        Ok(())
    }
}

fn check(input: &str) -> Result<(), VersionError> {
    if input.is_empty() {
        return Err(VersionError::Empty);
    }
    if input.len() > MAX_LEN {
        return Err(VersionError::TooLong);
    }
    if input.trim() != input {
        return Err(VersionError::Whitespace);
    }
    Ok(())
}

fn parse_version(input: &str) -> Result<Version, VersionError> {
    check(input)?;
    Version::parse(input).map_err(|_| VersionError::InvalidVersion)
}

fn parse_requirement(input: &str) -> Result<VersionReq, VersionError> {
    check(input)?;
    VersionReq::parse(input).map_err(|_| VersionError::InvalidRequirement)
}

/// Validates a semantic version and returns its fields.
///
/// # Errors
///
/// [`VersionError`] when the input is empty, too long, padded with whitespace or not a valid
/// `major.minor.patch[-pre][+build]` version (leading zeros in numbers are rejected).
pub fn parse(input: &str) -> Result<VersionParts, VersionError> {
    let v = parse_version(input)?;
    Ok(VersionParts {
        major: v.major,
        minor: v.minor,
        patch: v.patch,
        pre: v.pre.as_str().to_owned(),
        build: v.build.as_str().to_owned(),
    })
}

/// Validates a version requirement and returns its canonical text.
///
/// # Errors
///
/// [`VersionError`] when the input is empty, too long, padded with whitespace or not a valid
/// requirement.
pub fn parse_req(input: &str) -> Result<String, VersionError> {
    Ok(parse_requirement(input)?.to_string())
}

/// Whether `version` satisfies the requirement `req`.
///
/// # Errors
///
/// [`VersionError`] when either input is invalid.
pub fn satisfies(version: &str, req: &str) -> Result<bool, VersionError> {
    let v = parse_version(version)?;
    Ok(parse_requirement(req)?.matches(&v))
}

/// Compares two versions by semantic version precedence; build metadata is ignored.
///
/// # Errors
///
/// [`VersionError`] when either input is invalid.
pub fn compare(a: &str, b: &str) -> Result<Ordering, VersionError> {
    let (a, b) = (parse_version(a)?, parse_version(b)?);
    Ok(a.cmp_precedence(&b))
}
