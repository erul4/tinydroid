//! The headless host does not start an external browser.
pub fn home(_: &str, _: &str, _: Option<&str>) {}
pub fn tell(_: &str) -> bool { false }
pub fn said() -> Option<(u32, String)> { None }
pub fn kb() -> u64 { 0 }
pub fn end() {}
