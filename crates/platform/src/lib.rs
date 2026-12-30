#![forbid(unsafe_code)]

/// Platform helpers that stay independent of the operating system.
pub fn platform_name() -> &'static str {
    #[cfg(windows)]
    {
        "windows"
    }

    #[cfg(not(windows))]
    {
        "unknown"
    }
}
