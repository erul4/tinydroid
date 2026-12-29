//! Host runtime for Intel macOS.
#[path = "../unix/fs.rs"]
pub mod fs;
#[path = "../unix/sock.rs"]
pub mod sock;
pub mod one;
#[cfg(target_arch = "x86_64")]
#[path = "../unix/browser.rs"]
pub mod browser;
pub mod page;
mod fault;
mod code;
pub use code::dex_space;
#[cfg(target_arch = "x86_64")]
pub use code::arm64_space;
use std::os::fd::AsRawFd;

pub fn init() { fault::init(); }
pub fn random(b: &mut [u8]) { use std::io::Read; std::fs::File::open("/dev/urandom").unwrap().read_exact(b).unwrap(); }
pub fn seal(b: &[u8]) -> Option<Vec<u8>> { Some(b.to_vec()) }
pub fn unseal(b: &[u8]) -> Option<Vec<u8>> { Some(b.to_vec()) }
pub fn private(p: &str, b: &[u8]) -> std::io::Result<()> { use std::io::Write; use std::os::unix::fs::OpenOptionsExt; let _ = std::fs::remove_file(p); std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(p)?.write_all(b) }
pub fn forget(_: &[u8]) {}
pub fn exact(_: usize, _: usize) {}
pub fn parts() -> String { String::new() }
pub fn resident() -> (u64, u64) {
    let mut info: libc::proc_taskinfo = unsafe { std::mem::zeroed() };
    let n = std::mem::size_of_val(&info) as i32;
    let got = unsafe { libc::proc_pidinfo(libc::getpid(), libc::PROC_PIDTASKINFO, 0, (&mut info as *mut libc::proc_taskinfo).cast(), n) };
    (if got == n { info.pti_resident_size >> 10 } else { 0 }, 0)
}
pub fn shown() -> (u64, u64) { resident() }
pub fn most() -> u64 { unsafe { let mut u: libc::rusage = std::mem::zeroed(); if libc::getrusage(libc::RUSAGE_SELF, &mut u) == 0 { u.ru_maxrss.max(0) as u64 >> 10 } else { 0 } } }
pub fn usage() -> (u64, u64, u64, u64) { (resident().0, 0, 0, 0) }
pub fn written() -> u64 { 0 }
pub fn zone() -> String {
    let local = std::fs::read_link("/etc/localtime").ok().and_then(|p| Some(p.to_str()?.split_once("zoneinfo/")?.1.to_owned()));
    let offset = unsafe { let t = libc::time(std::ptr::null_mut()); let mut m: libc::tm = std::mem::zeroed(); libc::localtime_r(&t, &mut m); m.tm_gmtoff / 60 };
    [std::env::var("TZ").ok(), local, Some(format!("{offset:+}"))].into_iter().flatten().collect::<Vec<_>>().join("\n")
}
pub fn languages() -> String {
    let of = |v: &[&str]| v.iter().find_map(|k| std::env::var(k).ok().filter(|v| !v.is_empty())).unwrap_or_default().split('.').next().unwrap().replace('_', "-");
    tinydroid_core::machine::languages(&[of(&["LC_ALL", "LC_MESSAGES", "LANG"])], &of(&["LC_ALL", "LC_TIME", "LANG"]))
}
pub fn hours() -> Option<bool> { None }
fn clock(id: libc::clockid_t) -> u64 { unsafe { let mut t: libc::timespec = std::mem::zeroed(); libc::clock_gettime(id, &mut t); t.tv_sec as u64 * 1_000_000_000 + t.tv_nsec as u64 } }
pub fn spent() -> u64 { clock(libc::CLOCK_PROCESS_CPUTIME_ID) }
pub fn alone() -> u64 { clock(libc::CLOCK_THREAD_CPUTIME_ID) }
pub fn cpu() -> f64 { spent() as f64 / 1e9 }
pub fn map(p: &str) -> Result<&'static [u8], String> {
    let f = std::fs::File::open(p).map_err(|e| format!("{p}: {e}"))?;
    let n = f.metadata().map_err(|e| format!("{p}: {e}"))?.len() as usize;
    if n == 0 { return Ok(&[]); }
    unsafe {
        let a = libc::mmap(std::ptr::null_mut(), n, libc::PROT_READ, libc::MAP_PRIVATE, f.as_raw_fd(), 0);
        if a == libc::MAP_FAILED { return Err(format!("{p}: {}", std::io::Error::last_os_error())); }
        Ok(std::slice::from_raw_parts(a.cast(), n))
    }
}
pub fn again(args: &[String]) -> ! {
    use std::os::unix::process::CommandExt;
    let exe = std::env::current_exe().expect("current executable");
    let e = std::process::Command::new(exe).args(args).env("TINYDROID_DARWIN_CLAIM", format!("{}:{}", std::process::id(), one::keep())).exec();
    panic!("exec: {e}")
}
pub fn game(_: bool) {}
pub fn crowd() {}
pub fn inherit(s: sock::Sock) { unsafe { libc::fcntl(s, libc::F_SETFD, 0); } }

/// The guest expects Linux errno values, with zero still meaning success.
pub fn errno(e: i32) -> i32 {
    match e {
        0..=10 | 12..=34 => e,
        libc::EAGAIN => 11, libc::EDEADLK => 35, libc::ENAMETOOLONG => 36,
        libc::ENOLCK => 37, libc::ENOSYS => 38, libc::ENOTEMPTY => 39, libc::ELOOP => 40,
        libc::ENOTSOCK => 88, libc::EDESTADDRREQ => 89, libc::EMSGSIZE => 90, libc::EPROTOTYPE => 91,
        libc::ENOPROTOOPT => 92, libc::EPROTONOSUPPORT => 93, libc::ESOCKTNOSUPPORT => 94,
        libc::ENOTSUP | libc::EOPNOTSUPP => 95, libc::EAFNOSUPPORT => 97, libc::EADDRINUSE => 98,
        libc::EADDRNOTAVAIL => 99, libc::ENETDOWN => 100, libc::ENETUNREACH => 101, libc::ENETRESET => 102,
        libc::ECONNABORTED => 103, libc::ECONNRESET => 104, libc::ENOBUFS => 105, libc::EISCONN => 106,
        libc::ENOTCONN => 107, libc::ESHUTDOWN => 108, libc::ETIMEDOUT => 110, libc::ECONNREFUSED => 111,
        libc::EHOSTUNREACH => 113, libc::EALREADY => 114, libc::EINPROGRESS => 115, _ => 5,
    }
}
pub mod gl {
    pub fn open(_: bool) -> Result<Box<dyn tinydroid_core::gl::host::Driver>, String> { Err("GPU rendering is not available on Darwin".into()) }
}
pub mod link {
    pub fn claim(_: &[String], _: &[String]) -> Vec<String> { vec![] }
    pub fn release(_: &[String]) {}
    pub fn listen(_: &str) {}
    pub fn come() -> Option<String> { None }
    pub fn send(_: &str, _: &str) -> bool { false }
}

#[cfg(test)]
mod tests {
    use super::fs::HostFs;
    use tinydroid_core::vfs::{Fs, EEXIST, O_CREAT, O_EXCL};

    #[test]
    fn tcp_connect_completion() {
        use super::sock;
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let fd = sock::open(false).unwrap();
        let started = sock::connect(fd, ([127, 0, 0, 1], listener.local_addr().unwrap().port()));
        let until = std::time::Instant::now() + std::time::Duration::from_secs(2);
        let completed = loop {
            let result = sock::connected(fd);
            if result.is_some() || std::time::Instant::now() >= until { break result; }
            sock::wait(&[(fd, true)], 10_000_000);
        };
        sock::close(fd);
        assert!(matches!(started, Ok(()) | Err(115)), "{started:?}");
        assert_eq!(completed, Some(0));
        assert_eq!(super::errno(libc::EIO), 5);
        assert_eq!(super::errno(libc::ECONNREFUSED), 111);
    }

    #[test]
    fn guest_open_flags_and_mappings() {
        let d = std::env::temp_dir().join(format!("tinydroid-darwin-fs-{}", std::process::id()));
        std::fs::create_dir(&d).unwrap();
        let data = d.to_str().unwrap();
        let mut fs = HostFs::new(data, data);
        let name = "/data/local/tmp/check";
        let h = fs.open(name, 2 | O_CREAT | O_EXCL, 0o600).unwrap();
        assert_eq!(fs.open(name, 2 | O_CREAT | O_EXCL, 0o600), Err(EEXIST));
        assert_eq!(fs.write(h, 0, b"darwin"), Ok(6));
        let p = fs.map(h, 1, 5, false, false).unwrap();
        assert_eq!(unsafe { std::slice::from_raw_parts(p, 5) }, b"arwin");
        fs.unmap(p, 5);
        fs.close(h);
        assert_eq!(fs.list("/data/local/tmp").unwrap(), ["check"]);
        std::fs::remove_dir_all(d).unwrap();
    }
}

/// Check inherited sockets before taking ownership of any raw descriptor.
pub fn adb_fds(k: &str) -> bool {
    fn addr(fd: i32, peer: bool) -> Option<libc::sockaddr_in> {
        unsafe {
            let mut a: libc::sockaddr_in = std::mem::zeroed();
            let (p, mut n) = ((&mut a as *mut libc::sockaddr_in).cast(), std::mem::size_of_val(&a) as libc::socklen_t);
            let r = if peer { libc::getpeername(fd, p, &mut n) } else { libc::getsockname(fd, p, &mut n) };
            (r == 0 && n as usize == std::mem::size_of_val(&a) && a.sin_family as i32 == libc::AF_INET
                && a.sin_addr.s_addr.to_ne_bytes() == [127, 0, 0, 1]).then_some(a)
        }
    }
    fn valid(fd: i32, listening: bool) -> bool {
        if fd <= 2 || unsafe { libc::fcntl(fd, libc::F_GETFD) } != 0 { return false; }
        // Darwin does not expose SO_ACCEPTCONN via getsockopt.
        const TCPS_LISTEN: u8 = 1;
        unsafe {
            let mut state: libc::tcp_connection_info = std::mem::zeroed();
            let mut n = std::mem::size_of_val(&state) as libc::socklen_t;
            libc::getsockopt(fd, libc::IPPROTO_TCP, libc::TCP_CONNECTION_INFO, (&mut state as *mut libc::tcp_connection_info).cast(), &mut n) == 0
                && n > 0 && (state.tcpi_state == TCPS_LISTEN) == listening
        }
    }
    let mut fields = k.split(',');
    let Some(l) = fields.next().and_then(|s| s.parse::<i32>().ok()) else { return false };
    let Some(local) = addr(l, false).filter(|_| valid(l, true)) else { return false };
    let mut seen = vec![l];
    for field in fields {
        let Some(fd) = field.split_once(':').and_then(|(fd, _)| fd.parse::<i32>().ok()) else { return false };
        if seen.len() == 5 || seen.contains(&fd) || !valid(fd, false)
            || !addr(fd, false).is_some_and(|a| a.sin_port == local.sin_port) || addr(fd, true).is_none() { return false; }
        seen.push(fd);
    }
    true
}

#[cfg(test)]
#[test]
fn inherited_adb_sockets_are_loopback_and_unique() {
    use std::net::{TcpListener, TcpStream};
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
    let (peer, _) = listener.accept().unwrap();
    let (l, p, c) = (listener.as_raw_fd(), peer.as_raw_fd(), client.as_raw_fd());
    assert!(!adb_fds(&l.to_string()));
    inherit(l);
    inherit(p);
    inherit(c);
    assert!(adb_fds(&l.to_string()));
    assert!(adb_fds(&format!("{l},{p}:state")));
    assert!(!adb_fds(&format!("{l},{p}:state,{p}:again")));
    assert!(!adb_fds(&format!("{l},{c}:state")));
    let all = TcpListener::bind(("0.0.0.0", 0)).unwrap();
    inherit(all.as_raw_fd());
    assert!(!adb_fds(&all.as_raw_fd().to_string()));
}
