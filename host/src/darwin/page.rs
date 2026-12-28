//! Plain mappings only; no fault handler or paging thread.
pub fn space() {}
pub fn ours(_: &std::process::Child) {}
pub fn lone<T: Send + 'static>(f: fn(T), x: T) -> bool { std::thread::Builder::new().spawn(move || f(x)).is_ok() }
pub fn own(n: usize) -> *mut u8 {
    let p = unsafe { libc::mmap(std::ptr::null_mut(), n, 3, libc::MAP_PRIVATE | libc::MAP_ANONYMOUS, -1, 0) };
    if p == libc::MAP_FAILED { std::ptr::null_mut() } else { p.cast() }
}
pub fn give(p: *mut u8, n: usize) { unsafe { libc::munmap(p.cast(), n); } }
