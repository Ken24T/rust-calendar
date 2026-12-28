//! Shared diagnostics for the desktop and the Linux installer.
pub const BUILD: &str = if cfg!(debug_assertions) {
    "debug"
} else {
    "release"
};
pub const REVISION: &str = env!("CALENDAR_REVISION");
pub const COMPILER: &str = env!("CALENDAR_RUSTC");

pub fn version() -> String {
    format!(
        "Rust Calendar {} ({REVISION}, {BUILD})",
        env!("CARGO_PKG_VERSION")
    )
}
