//! An ordered, case-insensitive header map.

use super::error::Error;

/// Whether `b` is an RFC 9110 `tchar`.
pub(crate) fn is_tchar(b: u8) -> bool {
    b.is_ascii_alphanumeric()
        || matches!(
            b,
            b'!' | b'#'
                | b'$'
                | b'%'
                | b'&'
                | b'\''
                | b'*'
                | b'+'
                | b'-'
                | b'.'
                | b'^'
                | b'_'
                | b'`'
                | b'|'
                | b'~'
        )
}

/// Whether `s` is a non-empty RFC 9110 token.
pub(crate) fn is_token(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(is_tchar)
}

/// Whether `s` is a valid field value (no control bytes except HT).
pub(crate) fn is_field_value(s: &str) -> bool {
    s.bytes().all(|b| b == b'\t' || (b >= 0x20 && b != 0x7F))
}

/// An ordered list of header fields with case-insensitive name lookup.
///
/// Insertion order is preserved and repeated names are kept as separate entries. Names are
/// validated tokens; values are validated and stored without leading or trailing space or tab.
/// A parsed head is bounded by `Limits::max_headers`; [`append`](Self::append) itself does not
/// count entries.
///
/// Equality (`==`) is byte-wise and order-sensitive: two maps are equal only when they hold the
/// same names with the same case and the same values in the same order, although lookups are
/// ASCII case-insensitive. Normalize both sides first when a semantic comparison is needed.
///
/// `Debug` redacts the values of credential-bearing fields (`Authorization`,
/// `Proxy-Authorization`, `Cookie`, `Set-Cookie`, `Authentication-Info`,
/// `Proxy-Authentication-Info`, `X-Api-Key`, `X-Auth-Token`; names compare
/// ASCII case-insensitively) as `<redacted>`, so a logged head or event does not leak them.
/// [`get`](Self::get), [`iter`](Self::iter) and the encoders return the real values.
///
/// # Examples
///
/// ```
/// use pawells_core::http::HeaderMap;
///
/// let mut headers = HeaderMap::new();
/// headers.append("Host", "example.test")?;
/// headers.append("Accept", "a")?;
/// headers.append("accept", "b")?;
/// assert_eq!(headers.get("HOST"), Some("example.test"));
/// assert_eq!(headers.get_all("Accept").collect::<Vec<_>>(), ["a", "b"]);
/// assert_eq!(headers.len(), 3);
/// # Ok::<(), pawells_core::http::Error>(())
/// ```
#[derive(Clone, Default, PartialEq, Eq)]
pub struct HeaderMap {
    entries: Vec<(String, String)>,
}

/// Field names whose values `Debug` never prints.
const SENSITIVE: &[&str] = &[
    "authorization",
    "proxy-authorization",
    "cookie",
    "set-cookie",
    "authentication-info",
    "proxy-authentication-info",
    "x-api-key",
    "x-auth-token",
];

/// Whether the value of a field named `name` is a credential that `Debug` redacts.
fn is_sensitive(name: &str) -> bool {
    SENSITIVE.iter().any(|s| s.eq_ignore_ascii_case(name))
}

impl core::fmt::Debug for HeaderMap {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        let mut list = f.debug_list();
        for (n, v) in &self.entries {
            let shown = if is_sensitive(n) { "<redacted>" } else { v };
            list.entry(&(n, shown));
        }
        list.finish()
    }
}

impl HeaderMap {
    /// An empty map.
    ///
    /// # Examples
    ///
    /// ```
    /// assert!(pawells_core::http::HeaderMap::new().is_empty());
    /// ```
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds a field at the end.
    ///
    /// # Errors
    ///
    /// [`Error::MalformedHeader`] when `name` is not a token or `value` contains a control byte
    /// other than HT (so CR, LF and NUL are rejected).
    ///
    /// # Examples
    ///
    /// ```
    /// use pawells_core::http::{Error, HeaderMap};
    ///
    /// let mut headers = HeaderMap::new();
    /// headers.append("X-Id", "  7 ")?;
    /// assert_eq!(headers.get("x-id"), Some("7"));
    /// assert_eq!(headers.append("X-Id", "a\r\nb"), Err(Error::MalformedHeader));
    /// assert_eq!(headers.append("bad name", "a"), Err(Error::MalformedHeader));
    /// # Ok::<(), Error>(())
    /// ```
    pub fn append(&mut self, name: &str, value: &str) -> Result<(), Error> {
        let value = value.trim_matches([' ', '\t']);
        if !is_token(name) || !is_field_value(value) {
            return Err(Error::MalformedHeader);
        }
        self.entries.push((name.to_owned(), value.to_owned()));
        Ok(())
    }

    /// The value of the first field named `name` (ASCII case-insensitive).
    ///
    /// # Examples
    ///
    /// ```
    /// let mut headers = pawells_core::http::HeaderMap::new();
    /// headers.append("A", "1")?;
    /// assert_eq!(headers.get("a"), Some("1"));
    /// assert_eq!(headers.get("b"), None);
    /// # Ok::<(), pawells_core::http::Error>(())
    /// ```
    pub fn get(&self, name: &str) -> Option<&str> {
        self.entries
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }

    /// The values of every field named `name`, in insertion order.
    ///
    /// The values borrow from the map only, so they outlive `name`; the iterator itself borrows
    /// both.
    ///
    /// # Examples
    ///
    /// ```
    /// let mut headers = pawells_core::http::HeaderMap::new();
    /// headers.append("A", "1")?;
    /// headers.append("a", "2")?;
    /// assert_eq!(headers.get_all("A").count(), 2);
    /// let values: Vec<&str> = {
    ///     let name = String::from("a");
    ///     headers.get_all(&name).collect()
    /// };
    /// assert_eq!(values, ["1", "2"]);
    /// # Ok::<(), pawells_core::http::Error>(())
    /// ```
    pub fn get_all<'a, 'n>(&'a self, name: &'n str) -> impl Iterator<Item = &'a str> + use<'a, 'n> {
        self.entries
            .iter()
            .filter(move |(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }

    /// Whether any field is named `name`.
    ///
    /// # Examples
    ///
    /// ```
    /// let headers = pawells_core::http::HeaderMap::new();
    /// assert!(!headers.contains("A"));
    /// ```
    pub fn contains(&self, name: &str) -> bool {
        self.get(name).is_some()
    }

    /// Every field as `(name, value)` in insertion order.
    ///
    /// # Examples
    ///
    /// ```
    /// let mut headers = pawells_core::http::HeaderMap::new();
    /// headers.append("A", "1")?;
    /// assert_eq!(headers.iter().collect::<Vec<_>>(), [("A", "1")]);
    /// # Ok::<(), pawells_core::http::Error>(())
    /// ```
    pub fn iter(&self) -> impl Iterator<Item = (&str, &str)> {
        self.entries.iter().map(|(n, v)| (n.as_str(), v.as_str()))
    }

    /// The number of fields.
    ///
    /// # Examples
    ///
    /// ```
    /// assert_eq!(pawells_core::http::HeaderMap::new().len(), 0);
    /// ```
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether there are no fields.
    ///
    /// # Examples
    ///
    /// ```
    /// assert!(pawells_core::http::HeaderMap::new().is_empty());
    /// ```
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// An empty map with room for `n` fields.
    pub(crate) fn with_capacity(n: usize) -> Self {
        Self {
            entries: Vec::with_capacity(n),
        }
    }

    /// The number of bytes [`encode_fields`](Self::encode_fields) writes.
    pub(crate) fn encoded_len(&self) -> usize {
        self.entries
            .iter()
            .map(|(n, v)| n.len() + 2 + v.len() + 2)
            .sum()
    }

    /// Writes `Name: value\r\n` for every field. The caller reserves the room
    /// ([`encoded_len`](Self::encoded_len)) together with the rest of its output.
    pub(crate) fn encode_fields(&self, out: &mut Vec<u8>) {
        for (n, v) in &self.entries {
            out.extend_from_slice(n.as_bytes());
            out.extend_from_slice(b": ");
            out.extend_from_slice(v.as_bytes());
            out.extend_from_slice(b"\r\n");
        }
    }

    /// Whether any field named `name` has a comma-separated list item equal to `token`.
    ///
    /// The name and the item compare ASCII case-insensitively. Items are split on `,` and
    /// trimmed of leading and trailing space and tab; an empty `token` matches an empty item.
    ///
    /// # Examples
    ///
    /// ```
    /// let mut headers = pawells_core::http::HeaderMap::new();
    /// headers.append("Connection", "keep-alive, Upgrade")?;
    /// assert!(headers.has_list_token("connection", "upgrade"));
    /// assert!(!headers.has_list_token("connection", "close"));
    /// assert!(!headers.has_list_token("upgrade", "upgrade"));
    /// # Ok::<(), pawells_core::http::Error>(())
    /// ```
    pub fn has_list_token(&self, name: &str, token: &str) -> bool {
        self.get_all(name)
            .flat_map(|v| v.split(','))
            .any(|item| item.trim_matches([' ', '\t']).eq_ignore_ascii_case(token))
    }
}
