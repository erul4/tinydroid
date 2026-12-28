//! A device-wide lock on a devfs node that does not depend on the user's data path.
use crate::one::Claim;
use std::sync::atomic::{AtomicI32, Ordering::Relaxed};
static FD: AtomicI32 = AtomicI32::new(-1);
fn open() -> i32 { unsafe { libc::open(c"/dev/null".as_ptr(), libc::O_RDWR | libc::O_CLOEXEC) } }
fn node(fd: i32) -> bool {
    unsafe {
        let (mut a, mut b): (libc::stat, libc::stat) = std::mem::zeroed();
        libc::fstat(fd, &mut a) == 0 && libc::stat(c"/dev/null".as_ptr(), &mut b) == 0
            && a.st_mode & libc::S_IFMT == libc::S_IFCHR && (a.st_dev, a.st_ino, a.st_rdev) == (b.st_dev, b.st_ino, b.st_rdev)
    }
}
fn lock(fd: i32) -> bool {
    unsafe { libc::flock(fd, libc::LOCK_EX | libc::LOCK_NB) == 0 }
}
pub fn claim() -> Claim {
    // Darwin shares one lock namespace between flock and fcntl. Keep the open-file
    // lock across exec, and only adopt a descriptor marked for this process.
    if let Ok(s) = std::env::var("TINYDROID_DARWIN_CLAIM") {
        let fd = s.split_once(':').and_then(|(pid, fd)| (pid.parse::<u32>().ok()? == std::process::id()).then(|| fd.parse::<i32>().ok()).flatten()).unwrap_or(-1);
        std::env::remove_var("TINYDROID_DARWIN_CLAIM");
        if node(fd) && lock(fd) { super::sock::alone(fd); FD.store(fd, Relaxed); return Claim::Heir; }
    }
    let fd = open();
    if fd >= 0 && node(fd) && lock(fd) { FD.store(fd, Relaxed); return Claim::New; }
    let e = std::io::Error::last_os_error();
    if fd >= 0 { unsafe { libc::close(fd); } }
    if matches!(e.raw_os_error(), Some(libc::EAGAIN | libc::EACCES)) { Claim::Taken } else { Claim::Unknown(format!("/dev/null: {e}")) }
}
pub fn keep() -> i32 { let fd = FD.load(Relaxed); if node(fd) { super::inherit(fd); } fd }
pub fn look() -> bool { let fd = FD.load(Relaxed); node(fd) && lock(fd) }
pub fn whose() -> Option<i32> { None }
pub fn child() -> bool { false }
