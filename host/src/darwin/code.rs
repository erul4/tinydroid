//! Executable memory for Intel macOS JIT code.
use std::io;

struct Mapping { start: *mut u8, len: usize }

impl Mapping {
    fn new(at: *mut u8, len: usize, prot: i32, flags: i32, fd: i32) -> io::Result<Self> {
        let p = unsafe { libc::mmap(at.cast(), len, prot, flags, fd, 0) };
        if p == libc::MAP_FAILED { Err(io::Error::last_os_error()) }
        else { Ok(Self { start: p.cast(), len }) }
    }
}

impl Drop for Mapping {
    fn drop(&mut self) { unsafe { libc::munmap(self.start.cast(), self.len); } }
}

struct Code { rw: Mapping, rx_and_shelf: Mapping }

impl Code {
    fn new(len: usize, shelf: usize) -> io::Result<Self> {
        use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
        use std::os::unix::ffi::OsStrExt;
        let page = unsafe { libc::sysconf(libc::_SC_PAGESIZE) } as usize;
        let span = len.checked_add(shelf).filter(|&n| n <= isize::MAX as usize);
        let Some(span) = span.filter(|_| len != 0 && len % page == 0 && shelf % page == 0)
            else { return Err(io::Error::from(io::ErrorKind::InvalidInput)); };
        let mut path = std::env::temp_dir().join("tinydroid-code.XXXXXX").as_os_str().as_bytes().to_vec();
        path.push(0);
        let raw = unsafe { libc::mkstemp(path.as_mut_ptr().cast()) };
        if raw < 0 { return Err(io::Error::last_os_error()); }
        let fd = unsafe { OwnedFd::from_raw_fd(raw) };
        unsafe {
            if libc::unlink(path.as_ptr().cast()) != 0 || libc::fcntl(raw, libc::F_SETFD, libc::FD_CLOEXEC) < 0
                || libc::ftruncate(raw, len as i64) != 0 { return Err(io::Error::last_os_error()); }
        }
        let rw = Mapping::new(std::ptr::null_mut(), len, libc::PROT_READ | libc::PROT_WRITE, libc::MAP_SHARED, fd.as_raw_fd())?;
        let rx_and_shelf = Mapping::new(std::ptr::null_mut(), span, libc::PROT_NONE, libc::MAP_PRIVATE | libc::MAP_ANON, -1)?;
        // MAP_FIXED replaces only the prefix of the reservation we own.
        let rx = Mapping::new(rx_and_shelf.start, len, libc::PROT_READ | libc::PROT_EXEC,
                              libc::MAP_SHARED | libc::MAP_FIXED, fd.as_raw_fd())?;
        std::mem::forget(rx); // The whole interval is now owned by rx_and_shelf.
        Ok(Self { rw, rx_and_shelf })
    }
}

pub fn dex_space() -> Result<tinydroid_core::dj::Space, &'static str> {
    use std::sync::atomic::{AtomicBool, Ordering};
    static TAKEN: AtomicBool = AtomicBool::new(false);
    if TAKEN.swap(true, Ordering::AcqRel) { return Err("Darwin DEX space already in use"); }
    let len = 64 << 20;
    let code = Code::new(len, 0).map_err(|_| "cannot map Darwin DEX code")?;
    // No persistent code shelf or page reclamation in the experiment.
    let s = tinydroid_core::dj::Space {
        rw: code.rw.start as usize, rx: code.rx_and_shelf.start as usize,
        len, more: 0, drop: |_, _, _| {},
    };
    std::mem::forget(code); // The runtime uses both views until process exit.
    Ok(s)
}

#[cfg(target_arch = "x86_64")]
pub fn arm64_space() -> Result<(), &'static str> {
    let len = 4 << 20;
    let code = Code::new(len, 0).map_err(|_| "cannot map Darwin ARM64 code")?;
    let rx = code.rx_and_shelf.start as usize;
    tinydroid_core::a64::jit::provide(tinydroid_core::a64::jit::Space {
        rw: code.rw.start as usize, rx, len, drop: |_, _, _| {}, traps: false,
    }, true);
    super::fault::allow_arm64(rx, len);
    std::mem::forget(code);
    Ok(())
}

#[test]
fn translated_arm64_fault() {
    use tinydroid_core::a64::{cpu::{Cpu, Stop}, jit};
    const CHILD: &str = "TINYDROID_TEST_ARM64_FAULT_CHILD";
    if std::env::var_os(CHILD).is_none() {
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "os::code::translated_arm64_fault", "--nocapture"])
            .env(CHILD, "1").status().unwrap();
        assert!(status.success(), "{status}");
        return;
    }
    super::fault::init();
    arm64_space().unwrap();
    let page = unsafe { libc::sysconf(libc::_SC_PAGESIZE) } as usize;
    let p = unsafe { libc::mmap(std::ptr::null_mut(), page * 2, 3, libc::MAP_PRIVATE | libc::MAP_ANON, -1, 0) };
    assert_ne!(p, libc::MAP_FAILED);
    unsafe { p.cast::<u64>().write(42); }
    // Keep one translated load loop and one translated store loop.
    let code = [0xf9400020u32, 0x17ffffff, 0xf9000020, 0x17ffffff];
    let pc = code.as_ptr() as u64;
    let store_pc = pc + 8;
    let mut c = Cpu::default();
    c.pc = pc;
    c.x[1] = p as u64;
    assert_eq!(c.run(100_000).0, Stop::Budget);
    assert_eq!(c.x[0], 42);
    println!("before: {}", jit::report());
    assert_eq!(unsafe { libc::mprotect(p, page, libc::PROT_NONE) }, 0);
    c.pc = pc;
    let mut plain = c.clone();
    assert_eq!(plain.interpret(1).0, Stop::Fault(p as u64));
    assert_eq!(c.run(100_000).0, Stop::Fault(p as u64));
    assert_eq!((c.pc, c.x), (plain.pc, plain.x));
    let report = jit::report();
    println!("after: {report}");
    assert!(report.contains(" 1 traps,"), "{report}");

    // The translated store must also leave translated code on a guest fault,
    // without committing the write or losing the interpreter-visible state.
    assert_eq!(unsafe { libc::mprotect(p, page, libc::PROT_READ | libc::PROT_WRITE) }, 0);
    c.pc = store_pc;
    c.x[0] = 99;
    assert_eq!(c.run(100_000).0, Stop::Budget);
    assert_eq!(unsafe { p.cast::<u64>().read() }, 99);
    assert_eq!(unsafe { libc::mprotect(p, page, libc::PROT_READ) }, 0);
    c.pc = store_pc;
    let mut plain = c.clone();
    assert_eq!(plain.interpret(1).0, Stop::Fault(p as u64));
    assert_eq!(c.run(100_000).0, Stop::Fault(p as u64));
    assert_eq!((c.pc, c.x), (plain.pc, plain.x));
    assert_eq!(unsafe { p.cast::<u64>().read() }, 99);
    let report = jit::report();
    println!("after store: {report}");
    assert!(report.contains(" 2 traps,"), "{report}");

    // Vector load faults must restore the guest vector register and retry PC.
    let vector_code = [0x3dc00020u32, 0x17ffffff]; // ldr q0, [x1]; b .
    let vector_pc = vector_code.as_ptr() as u64;
    jit::jit().unwrap().forget(vector_pc, vector_pc + 8);
    assert_eq!(unsafe { libc::mprotect(p, page, libc::PROT_READ | libc::PROT_WRITE) }, 0);
    unsafe { p.cast::<u64>().write(0x1122_3344_5566_7788); p.cast::<u64>().add(1).write(0x99aa_bbcc_ddee_ff00); }
    c.pc = vector_pc;
    c.x[1] = p as u64;
    assert_eq!(c.run(100_000).0, Stop::Budget);
    assert_eq!(c.v[0], [0x1122_3344_5566_7788, 0x99aa_bbcc_ddee_ff00]);
    assert_eq!(unsafe { libc::mprotect(p, page, libc::PROT_NONE) }, 0);
    c.pc = vector_pc;
    let mut plain = c.clone();
    let traps = jit::jit().unwrap().stats.traps;
    assert_eq!(plain.interpret(1).0, Stop::Fault(p as u64));
    assert_eq!(c.run(100_000).0, Stop::Fault(p as u64));
    assert_eq!((c.pc, c.x, c.v), (plain.pc, plain.x, plain.v));
    assert_eq!(jit::jit().unwrap().stats.traps, traps + 1, "vector load did not fault in translated code");

    // Vector store faults must not commit any bytes or lose vector state.
    let vector_store = [0x3d800020u32, 0x17ffffff]; // str q0, [x1]; b .
    let vector_store_pc = vector_store.as_ptr() as u64;
    jit::jit().unwrap().forget(vector_store_pc, vector_store_pc + 8);
    assert_eq!(unsafe { libc::mprotect(p, page, libc::PROT_READ | libc::PROT_WRITE) }, 0);
    c.pc = vector_store_pc;
    c.v[0] = [0x0123_4567_89ab_cdef, 0xfedc_ba98_7654_3210];
    assert_eq!(c.run(100_000).0, Stop::Budget);
    let before = unsafe { [p.cast::<u64>().read(), p.cast::<u64>().add(1).read()] };
    assert_eq!(before, c.v[0]);
    assert_eq!(unsafe { libc::mprotect(p, page, libc::PROT_READ) }, 0);
    c.pc = vector_store_pc;
    let mut plain = c.clone();
    let traps = jit::jit().unwrap().stats.traps;
    assert_eq!(plain.interpret(1).0, Stop::Fault(p as u64));
    assert_eq!(c.run(100_000).0, Stop::Fault(p as u64));
    assert_eq!((c.pc, c.x, c.v), (plain.pc, plain.x, plain.v));
    assert_eq!(unsafe { [p.cast::<u64>().read(), p.cast::<u64>().add(1).read()] }, before);
    assert_eq!(jit::jit().unwrap().stats.traps, traps + 1, "vector store did not fault in translated code");

    // A vector load that begins in readable memory but crosses into a guard page
    // must retry at the guest instruction and report the first inaccessible byte.
    let edge = unsafe { p.cast::<u8>().add(page - 8) };
    assert_eq!(unsafe { libc::mprotect(p, page, libc::PROT_READ | libc::PROT_WRITE) }, 0);
    unsafe { edge.cast::<u64>().write(0x1122_3344_5566_7788); }
    assert_eq!(unsafe { libc::mprotect(p.cast::<u8>().add(page).cast(), page, libc::PROT_NONE) }, 0);
    c.pc = vector_pc;
    c.x[1] = edge as u64;
    c.v[0] = [0x55aa, 0xaa55];
    let mut plain = c.clone();
    let traps = jit::jit().unwrap().stats.traps;
    assert_eq!(plain.interpret(1).0, Stop::Fault(edge as u64 + 8));
    assert_eq!(c.run(100_000).0, Stop::Fault(edge as u64 + 8));
    assert_eq!((c.pc, c.x, c.v), (plain.pc, plain.x, plain.v));
    assert_eq!(jit::jit().unwrap().stats.traps, traps + 1, "cross-page vector load did not fault in translated code");

    // A cross-page store must not commit the writable half before the fault.
    unsafe { edge.cast::<u64>().write(0x8877_6655_4433_2211); }
    c.pc = vector_store_pc;
    c.x[1] = edge as u64;
    c.v[0] = [0x0123_4567_89ab_cdef, 0xfedc_ba98_7654_3210];
    let mut plain = c.clone();
    let traps = jit::jit().unwrap().stats.traps;
    assert_eq!(plain.interpret(1).0, Stop::Fault(edge as u64 + 8));
    assert_eq!(c.run(100_000).0, Stop::Fault(edge as u64 + 8));
    assert_eq!((c.pc, c.x, c.v), (plain.pc, plain.x, plain.v));
    assert_eq!(unsafe { edge.cast::<u64>().read() }, 0x8877_6655_4433_2211);
    assert_eq!(jit::jit().unwrap().stats.traps, traps + 1, "cross-page vector store did not fault in translated code");
    assert_eq!(unsafe { libc::mprotect(p.cast::<u8>().add(page).cast(), page, libc::PROT_READ | libc::PROT_WRITE) }, 0);

    // LDADD currently uses the interpreter fallback; preserve its state on fault and
    // assert that it does not claim translated-code recovery.
    let atomic_code = [0xf8220020u32, 0xd4400000]; // ldadd x2, x0, [x1]; hlt #0
    let atomic_pc = atomic_code.as_ptr() as u64;
    jit::jit().unwrap().forget(atomic_pc, atomic_pc + 8);
    assert_eq!(unsafe { libc::mprotect(p, page, libc::PROT_READ | libc::PROT_WRITE) }, 0);
    unsafe { p.cast::<u64>().write(42); }
    c.pc = atomic_pc;
    c.x[1] = p as u64;
    c.x[2] = 5;
    assert_eq!(c.run(100_000).0, Stop::Hle(0));
    assert_eq!(c.x[0], 42);
    assert_eq!(unsafe { p.cast::<u64>().read() }, 47);
    assert_eq!(unsafe { libc::mprotect(p, page, libc::PROT_READ) }, 0);
    c.pc = atomic_pc;
    let mut plain = c.clone();
    let traps = jit::jit().unwrap().stats.traps;
    assert_eq!(plain.interpret(1).0, Stop::Fault(p as u64));
    assert_eq!(c.run(100_000).0, Stop::Fault(p as u64));
    assert_eq!((c.pc, c.x, c.v), (plain.pc, plain.x, plain.v));
    assert_eq!(unsafe { p.cast::<u64>().read() }, 47);
    assert_eq!(jit::jit().unwrap().stats.traps, traps, "LDADD unexpectedly bypassed the interpreter fallback");
    assert_eq!(unsafe { libc::mprotect(p, page, libc::PROT_READ | libc::PROT_WRITE) }, 0);
    assert_eq!(c.run(100_000).0, Stop::Hle(0));
    assert_eq!(c.x[0], 47);
    assert_eq!(unsafe { p.cast::<u64>().read() }, 52);

    // CASP also remains in the interpreter, where its 128-bit compare-exchange
    // must preserve the faulting instruction and both register pairs.
    let casp_code = [0x4822_7c24u32, 0xd440_0000]; // casp x2, x3, x4, x5, [x1]; hlt #0
    let casp_pc = casp_code.as_ptr() as u64;
    jit::jit().unwrap().forget(casp_pc, casp_pc + 8);
    assert_eq!(unsafe { libc::mprotect(p, page, libc::PROT_READ | libc::PROT_WRITE) }, 0);
    unsafe { p.cast::<[u64; 2]>().write([8, 20]); }
    let mut casp = Cpu::default();
    casp.pc = casp_pc;
    casp.x[1..6].copy_from_slice(&[p as u64, 8, 20, 30, 40]);
    assert_eq!(casp.run(100_000).0, Stop::Hle(0));
    assert_eq!((casp.x[2], casp.x[3]), (8, 20));
    assert_eq!(unsafe { p.cast::<[u64; 2]>().read() }, [30, 40]);
    assert_eq!(unsafe { libc::mprotect(p, page, libc::PROT_READ) }, 0);
    casp.pc = casp_pc;
    // Match the current value so CASP reaches its protected compare-exchange.
    casp.x[1..6].copy_from_slice(&[p as u64, 30, 40, 50, 60]);
    let mut plain = casp.clone();
    let traps = jit::jit().unwrap().stats.traps;
    assert_eq!(plain.interpret(1).0, Stop::Fault(p as u64));
    assert_eq!(casp.run(100_000).0, Stop::Fault(p as u64));
    assert_eq!((casp.pc, casp.x, casp.v), (plain.pc, plain.x, plain.v));
    assert_eq!(unsafe { p.cast::<[u64; 2]>().read() }, [30, 40]);
    assert_eq!(jit::jit().unwrap().stats.traps, traps, "CASP unexpectedly bypassed the interpreter fallback");
    assert_eq!(unsafe { libc::mprotect(p, page, libc::PROT_READ | libc::PROT_WRITE) }, 0);
    assert_eq!(casp.run(100_000).0, Stop::Hle(0));
    assert_eq!((casp.x[2], casp.x[3]), (30, 40));
    assert_eq!(unsafe { p.cast::<[u64; 2]>().read() }, [50, 60]);
    let report = jit::report();
    println!("after vector and atomic faults: {report}");
    assert!(report.contains(" 6 traps,"), "{report}");
    assert_eq!(unsafe { libc::munmap(p, page * 2) }, 0);
}

#[test]
fn unrelated_host_fault_with_jit() {
    use std::os::unix::process::ExitStatusExt;
    const CHILD: &str = "TINYDROID_TEST_UNRELATED_JIT_FAULT_CHILD";
    if std::env::var_os(CHILD).is_none() {
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "os::code::unrelated_host_fault_with_jit", "--nocapture"])
            .env(CHILD, "1").status().unwrap();
        assert!(matches!(status.signal(), Some(libc::SIGBUS | libc::SIGSEGV)), "{status}");
        return;
    }
    super::fault::init();
    arm64_space().unwrap();
    let page = unsafe { libc::sysconf(libc::_SC_PAGESIZE) as usize };
    let p = unsafe { libc::mmap(std::ptr::null_mut(), page, libc::PROT_NONE, libc::MAP_PRIVATE | libc::MAP_ANON, -1, 0) };
    assert_ne!(p, libc::MAP_FAILED);
    unsafe { core::arch::asm!("mov eax, [{p}]", p = in(reg) p, out("eax") _, options(nostack, readonly)); }
    panic!("unrelated host fault was swallowed while the ARM64 JIT handler was active");
}

#[test]
fn unrelated_host_fault_with_both_jit_spaces() {
    use std::os::unix::process::ExitStatusExt;
    const CHILD: &str = "TINYDROID_TEST_UNRELATED_BOTH_JIT_FAULT_CHILD";
    if std::env::var_os(CHILD).is_none() {
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "os::code::unrelated_host_fault_with_both_jit_spaces", "--nocapture"])
            .env(CHILD, "1").status().unwrap();
        assert!(matches!(status.signal(), Some(libc::SIGBUS | libc::SIGSEGV)), "{status}");
        return;
    }
    super::fault::init();
    dex_space().unwrap();
    arm64_space().unwrap();
    let page = unsafe { libc::sysconf(libc::_SC_PAGESIZE) as usize };
    let p = unsafe { libc::mmap(std::ptr::null_mut(), page, libc::PROT_NONE, libc::MAP_PRIVATE | libc::MAP_ANON, -1, 0) };
    assert_ne!(p, libc::MAP_FAILED);
    unsafe { core::arch::asm!("mov eax, [{p}]", p = in(reg) p, out("eax") _, options(nostack, readonly)); }
    panic!("unrelated host fault was swallowed while both JIT code spaces were mapped");
}

#[test]
fn executable_mapping() {
    use std::os::unix::process::ExitStatusExt;
    use tinydroid_core::a64::jit::x86::{Asm, RAX};
    let p = unsafe { libc::sysconf(libc::_SC_PAGESIZE) } as usize;
    let code = Code::new(p, 2 * p).unwrap();
    let rw = code.rw.start;
    let rx = code.rx_and_shelf.start;
    let emit = |value| {
        let mut a = Asm::new(rx as u64, false, false);
        a.movi(RAX, value);
        a.ret();
        unsafe { std::ptr::copy_nonoverlapping(a.b.as_ptr(), rw, a.b.len()); }
    };
    emit(42);
    if let Ok(mode) = std::env::var("TINYDROID_TEST_CODE_PERMISSIONS") {
        unsafe {
            libc::signal(libc::SIGBUS, libc::SIG_DFL);
            libc::signal(libc::SIGSEGV, libc::SIG_DFL);
            match mode.as_str() {
                "write-rx" => core::arch::asm!("mov byte ptr [{p}], 0", p = in(reg) rx, options(nostack)),
                "execute-rw" => { let _ = std::hint::black_box(std::mem::transmute::<_, extern "C" fn() -> u64>(rw)()); }
                "read-shelf" => core::arch::asm!("mov al, [{p}]", p = in(reg) rx.add(p), out("al") _, options(nostack)),
                _ => panic!("Unknown test mode"),
            }
        }
        panic!("Mapping permitted {mode}");
    }
    let call = unsafe { std::mem::transmute::<_, extern "C" fn() -> u64>(rx) };
    assert_eq!(call(), 42);
    emit(73);
    assert_eq!(call(), 73);
    for mode in ["write-rx", "execute-rw", "read-shelf"] {
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "os::code::executable_mapping"])
            .env("TINYDROID_TEST_CODE_PERMISSIONS", mode).status().unwrap();
        assert!(matches!(status.signal(), Some(libc::SIGBUS | libc::SIGSEGV)), "{mode}: {status}");
    }
}
