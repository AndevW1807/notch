#![forbid(unsafe_code)]

/// App SQLite access. Schema and connections land in later phases.
pub fn data_dir_name() -> &'static str {
    "notch"
}
