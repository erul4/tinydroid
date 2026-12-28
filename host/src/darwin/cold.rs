//! No packed pages until Darwin fault handling has been validated.
pub fn aside() {}
pub fn thaw() {}
pub fn on() -> bool { false }
pub fn guest(_: usize, _: usize, _: i32, _: bool, _: bool) {}
pub fn gone(_: usize, _: usize) {}
pub fn whole(_: usize, _: usize) {}
pub fn parts() -> String { String::new() }
pub fn opened() -> (u64, u64) { (0, 0) }
pub fn packed_bytes(_: usize, _: usize) -> (usize, usize) { (0, 0) }
pub fn open_bytes(_: usize, n: usize) -> usize { n }
pub struct Blind;
impl Drop for Blind { fn drop(&mut self) {} }
pub fn blind() -> Blind { Blind }
