#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorCode {
    VersionMismatch,
    DictionaryConflict,
    BadStringId,
    Other(u16),
}
