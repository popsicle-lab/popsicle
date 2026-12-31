//! Records two machines may change at once: topics, issue order, questions
//! (PDR-029).

/// Why two versions do not become one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotMerged {
    /// Not a record that is merged.
    Whole,
    /// At most one side changed it.
    OneSided,
    /// Both sides changed this to different things.
    Clash(String),
}

/// `mine` and `theirs`, both changed since `base`, as one.
pub fn merge(
    _path: &str,
    _base: &[u8],
    _mine: &[u8],
    _theirs: &[u8],
) -> Result<Vec<u8>, NotMerged> {
    Err(NotMerged::Whole)
}
