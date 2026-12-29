//! Recover only labeled interpreter accesses to guest memory.
use std::ffi::c_void;
use std::sync::Once;

core::arch::global_asm!(
    ".globl _tinydroid_fetch",
    "_tinydroid_fetch:",
    "mov eax, [rdi]",
    "ret",
    ".globl _tinydroid_data_failed",
    "_tinydroid_data_failed:",
    "ret",
    ".globl _tinydroid_fetch_failed",
    "_tinydroid_fetch_failed:",
    "mov rax, -1",
    "ret",
);

extern "C" {
    fn tinydroid_fetch(addr: u64) -> u64;
    fn tinydroid_fetch_failed();
    fn tinydroid_data_failed();
}

// The instruction at entry of each load, and the labeled guest store, are
// the only recoverable sites. The other operand is a host stack temporary.
macro_rules! transfer {
    ($load:ident, $store:ident, $site:ident, $mov:literal, $reg:literal) => {
        core::arch::global_asm!(concat!(
            ".globl _", stringify!($load), ", _", stringify!($store), ", _", stringify!($site), "\n",
            "_", stringify!($load), ":\n",
            $mov, " ", $reg, ", [rdi]\n",
            $mov, " [rsi], ", $reg, "\n",
            "xor eax, eax\nret\n",
            "_", stringify!($store), ":\n",
            $mov, " ", $reg, ", [rsi]\n",
            "_", stringify!($site), ":\n",
            $mov, " [rdi], ", $reg, "\n",
            "xor eax, eax\nret\n",
        ));
        extern "C" {
            fn $load(addr: u64, data: *mut u8) -> u64;
            fn $store(addr: u64, data: *mut u8) -> u64;
            fn $site();
        }
    };
}
transfer!(td_load1, td_store1, td_site1, "mov", "al");
transfer!(td_load2, td_store2, td_site2, "mov", "ax");
transfer!(td_load4, td_store4, td_site4, "mov", "eax");
transfer!(td_load8, td_store8, td_site8, "mov", "rax");
transfer!(td_load16, td_store16, td_site16, "movdqu", "xmm0");

unsafe fn access(addr: u64, data: *mut u8, len: usize, write: bool) -> u64 {
    let pair = match len {
        1 => (td_load1 as Access, td_store1 as Access),
        2 => (td_load2 as Access, td_store2 as Access),
        4 => (td_load4 as Access, td_store4 as Access),
        8 => (td_load8 as Access, td_store8 as Access),
        16 => (td_load16 as Access, td_store16 as Access),
        _ => unreachable!("unsupported guest operand width"),
    };
    (if write { pair.1 } else { pair.0 })(addr, data)
}
type Access = unsafe extern "C" fn(u64, *mut u8) -> u64;

// Only the locked guest operand is recoverable. Stack-buffer accesses and
// the save/restore of RBX retain the original host fault disposition.
macro_rules! atomic {
    ($entry:ident, $site:ident, $acc:literal, $src:literal) => {
        core::arch::global_asm!(concat!(
            ".globl _", stringify!($entry), ", _", stringify!($site), "\n",
            "_", stringify!($entry), ":\n",
            "mov rax, [rsi]\nmov rcx, [rsi + 16]\n",
            "_", stringify!($site), ":\n",
            "lock cmpxchg [rdi], ", $src, "\n",
            "mov [rsi], ", $acc, "\nxor eax, eax\nret\n",
        ));
        extern "C" {
            fn $entry(addr: u64, buf: *mut u64) -> u64;
            fn $site();
        }
    };
}
atomic!(td_cas1, td_cas_site1, "al", "cl");
atomic!(td_cas2, td_cas_site2, "ax", "cx");
atomic!(td_cas4, td_cas_site4, "eax", "ecx");
atomic!(td_cas8, td_cas_site8, "rax", "rcx");

core::arch::global_asm!(
    ".globl _td_cas16, _td_cas_site16, _td_cas_failed16",
    "_td_cas16:",
    "push rbx",
    "mov rax, [rsi]",
    "mov rdx, [rsi + 8]",
    "mov rbx, [rsi + 16]",
    "mov rcx, [rsi + 24]",
    "_td_cas_site16:",
    "lock cmpxchg16b [rdi]",
    "mov [rsi], rax",
    "mov [rsi + 8], rdx",
    "xor eax, eax",
    "_td_cas_failed16:",
    "pop rbx",
    "ret",
);

extern "C" {
    fn td_cas16(addr: u64, buf: *mut u64) -> u64;
    fn td_cas_site16();
    fn td_cas_failed16();
}

unsafe fn compare_exchange(addr: u64, buf: &mut [u64; 4], len: usize) -> u64 {
    let f = match len {
        1 => td_cas1,
        2 => td_cas2,
        4 => td_cas4,
        8 => td_cas8,
        16 if std::arch::is_x86_feature_detected!("cmpxchg16b") => td_cas16,
        16 => return addr,
        _ => unreachable!("unsupported guest atomic width"),
    };
    f(addr, buf.as_mut_ptr())
}

mod translated {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use tinydroid_core::a64::{jit, trap::Regs};
    static START: AtomicUsize = AtomicUsize::new(0);
    static LEN: AtomicUsize = AtomicUsize::new(0);

    pub fn allow(rx: usize, len: usize) {
        START.store(rx, Ordering::Relaxed);
        LEN.store(len, Ordering::Release);
    }

    pub unsafe fn resume(m: libc::mcontext_t) -> bool {
        let len = LEN.load(Ordering::Acquire);
        let r = &mut (*m).__ss;
        // Never route a fault in a Rust/HLE frame through the translated-code handler.
        if (r.__rip as usize).wrapping_sub(START.load(Ordering::Relaxed)) >= len
            || (*m).__es.__trapno != 14 { return false; }
        let fp = (&raw const (*m).__fs.__fpu_xmm0).cast::<[[u64; 2]; 16]>();
        let xmm = fp.read_unaligned();
        let mut ctx = Regs {
            gp: [r.__rax, r.__rcx, r.__rdx, r.__rbx, r.__rsp, r.__rbp, r.__rsi, r.__rdi,
                 r.__r8, r.__r9, r.__r10, r.__r11, r.__r12, r.__r13, r.__r14, r.__r15],
            ip: r.__rip, flags: r.__rflags, xmm: xmm.as_ptr(),
        };
        if !jit::fault(&mut ctx) { return false; }
        [r.__rax, r.__rcx, r.__rdx, r.__rbx, r.__rsp, r.__rbp, r.__rsi, r.__rdi,
         r.__r8, r.__r9, r.__r10, r.__r11, r.__r12, r.__r13, r.__r14, r.__r15] = ctx.gp;
        r.__rip = ctx.ip;
        r.__rflags = ctx.flags;
        true
    }
}
pub use translated::allow as allow_arm64;

static mut BUS: std::mem::MaybeUninit<libc::sigaction> = std::mem::MaybeUninit::uninit();
static mut SEGV: std::mem::MaybeUninit<libc::sigaction> = std::mem::MaybeUninit::uninit();

unsafe extern "C" fn recover(sig: i32, info: *mut libc::siginfo_t, context: *mut c_void) {
    if !info.is_null() && (*info).si_code > 0 && !context.is_null() {
        let m = (*(context.cast::<libc::ucontext_t>())).uc_mcontext;
        if !m.is_null() {
            if translated::resume(m) { return; }
            let r = &mut (*m).__ss;
            let addr = (*info).si_addr() as u64;
            if r.__rip == tinydroid_fetch as *const () as u64 && addr == r.__rdi {
                r.__rip = tinydroid_fetch_failed as *const () as u64;
                return;
            }
            for (site, len) in [
                (td_cas_site1 as unsafe extern "C" fn(), 1),
                (td_cas_site2, 2), (td_cas_site4, 4), (td_cas_site8, 8), (td_cas_site16, 16),
            ] {
                if r.__rip == site as *const () as u64 && addr.wrapping_sub(r.__rdi) < len {
                    r.__rax = addr;
                    let resume = if len == 16 { td_cas_failed16 } else { tinydroid_data_failed };
                    r.__rip = resume as *const () as u64;
                    return;
                }
            }
            for (read, write, len) in [
                (td_load1 as Access, td_site1 as unsafe extern "C" fn(), 1),
                (td_load2, td_site2, 2), (td_load4, td_site4, 4),
                (td_load8, td_site8, 8), (td_load16, td_site16, 16),
            ] {
                if (r.__rip == read as *const () as u64 || r.__rip == write as *const () as u64)
                    && addr.wrapping_sub(r.__rdi) < len
                {
                    r.__rax = addr;
                    r.__rip = tinydroid_data_failed as *const () as u64;
                    return;
                }
            }
        }
    }
    // Give unrelated faults back to the original disposition, including Rust's stack guard.
    let old = if sig == libc::SIGBUS { &raw const BUS } else { &raw const SEGV };
    if libc::sigaction(sig, old.cast(), std::ptr::null_mut()) != 0 { libc::_exit(128 + sig); }
    if info.is_null() || (*info).si_code <= 0 { libc::raise(sig); }
}

pub fn init() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| unsafe {
        let mut action: libc::sigaction = std::mem::zeroed();
        action.sa_sigaction = recover as *const () as usize;
        action.sa_flags = libc::SA_SIGINFO | libc::SA_ONSTACK;
        for (sig, old) in [(libc::SIGBUS, &raw mut BUS), (libc::SIGSEGV, &raw mut SEGV)] {
            assert_eq!(libc::sigaction(sig, std::ptr::null(), old.cast()), 0);
            assert_eq!(libc::sigaction(sig, &action, std::ptr::null_mut()), 0);
        }
        tinydroid_core::a64::trap::provide_fetch(tinydroid_fetch);
        tinydroid_core::a64::trap::provide_data(access);
        tinydroid_core::a64::trap::provide_cas(compare_exchange);
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::process::ExitStatusExt;
    use tinydroid_core::a64::cpu::{Cpu, Stop};

    #[test]
    fn interpreter_fetch_fault() {
        let child = std::env::var_os("TINYDROID_TEST_HOST_FETCH_FAULT").is_some();
        if child {
            unsafe {
                libc::signal(libc::SIGBUS, libc::SIG_DFL);
                libc::signal(libc::SIGSEGV, libc::SIG_DFL);
            }
        }
        init();
        let p = unsafe { libc::mmap(std::ptr::null_mut(), 4096, libc::PROT_NONE, libc::MAP_PRIVATE | libc::MAP_ANON, -1, 0) };
        assert_ne!(p, libc::MAP_FAILED);
        if child {
            // Same address and kind of read, but at an unrelated host instruction.
            unsafe { core::arch::asm!("mov eax, [{p}]", p = in(reg) p, out("eax") _, options(nostack, readonly)); }
            panic!("host fault was swallowed");
        }
        let code = [0x1400_0000u32]; // b .
        let good = code.as_ptr() as u64;
        let mut cpu = Cpu::default();
        for _ in 0..8 {
            cpu.pc = p as u64;
            assert_eq!(cpu.interpret(1), (Stop::Fault(p as u64), 1));
            assert_eq!(cpu.pc, p as u64);
            cpu.pc = good;
            assert_eq!(cpu.interpret(1), (Stop::Budget, 1));
            assert_eq!(cpu.pc, good);
        }
        assert_eq!(unsafe { libc::munmap(p, 4096) }, 0);
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "os::fault::tests::interpreter_fetch_fault"])
            .env("TINYDROID_TEST_HOST_FETCH_FAULT", "1").status().unwrap();
        assert!(matches!(status.signal(), Some(libc::SIGBUS | libc::SIGSEGV)), "{status}");
    }
    #[test]
    fn interpreter_data_fault() {
        init();
        let page = unsafe { libc::sysconf(libc::_SC_PAGESIZE) } as usize;
        let p = unsafe { libc::mmap(std::ptr::null_mut(), page * 2, libc::PROT_READ | libc::PROT_WRITE, libc::MAP_PRIVATE | libc::MAP_ANON, -1, 0) };
        assert_ne!(p, libc::MAP_FAILED);
        let end = unsafe { p.cast::<u8>().add(page) };
        assert_eq!(unsafe { libc::mprotect(end.cast(), page, libc::PROT_NONE) }, 0);
        let code = [
            0xf9400020u32, // ldr x0, [x1]
            0xf8008420, // str x0, [x1], #8
            0x3dc00020, // ldr q0, [x1]
            0x3d800020, // str q0, [x1]
        ];
        let mut cpu = Cpu::default();
        for (slot, address) in [(0, end as u64), (1, end as u64), (2, end as u64 - 8), (3, end as u64)] {
            let pc = (&code[slot]) as *const u32 as u64;
            cpu.pc = pc;
            cpu.x[0] = 42;
            cpu.x[1] = address;
            cpu.v[0] = [123, 456];
            let (stop, used) = cpu.interpret(1);
            assert!(matches!(stop, Stop::Fault(a) if a == end as u64 || (slot == 2 && a == address)), "slot {slot}: {stop:?}");
            assert_eq!(used, 1);
            assert_eq!(cpu.pc, pc);
            assert_eq!((cpu.x[0], cpu.x[1], cpu.v[0]), (42, address, [123, 456]));
        }
        // Unaligned data transfers must still work.
        cpu.x[1] = p as u64 + 1;
        cpu.pc = (&code[3]) as *const u32 as u64;
        assert_eq!(cpu.interpret(1), (Stop::Budget, 1));
        cpu.v[0] = [0; 2];
        cpu.pc = (&code[2]) as *const u32 as u64;
        assert_eq!(cpu.interpret(1), (Stop::Budget, 1));
        assert_eq!(cpu.v[0], [123, 456]);

        assert_eq!(unsafe { libc::mprotect(p, page, libc::PROT_READ) }, 0);
        cpu.pc = (&code[1]) as *const u32 as u64;
        assert_eq!(cpu.interpret(1), (Stop::Fault(p as u64 + 1), 1));
        assert_eq!(cpu.x[1], p as u64 + 1);
        assert_eq!(unsafe { libc::munmap(p, 2 * page) }, 0);
    }

    #[test]
    fn guarded_buffers_survive_concurrent_unmap_remap() {
        use std::sync::{atomic::{AtomicBool, Ordering}, Arc, Barrier};
        init();
        let page = unsafe { libc::sysconf(libc::_SC_PAGESIZE) as usize };
        let len = page * 2;
        let p = unsafe { libc::mmap(std::ptr::null_mut(), len, libc::PROT_READ | libc::PROT_WRITE, libc::MAP_PRIVATE | libc::MAP_ANON, -1, 0) };
        assert_ne!(p, libc::MAP_FAILED);
        unsafe { p.cast::<u8>().write_bytes(0x5a, len); }
        let start = Arc::new(Barrier::new(2));
        let done = Arc::new(AtomicBool::new(false));
        let (go, finished, second) = (start.clone(), done.clone(), p as usize + page);
        let changer = std::thread::spawn(move || {
            go.wait();
            for _ in 0..1000 {
                assert_eq!(unsafe { libc::munmap(second as *mut c_void, page) }, 0);
                std::thread::yield_now();
                let mapped = unsafe { libc::mmap(second as *mut c_void, page, libc::PROT_READ | libc::PROT_WRITE, libc::MAP_PRIVATE | libc::MAP_ANON | libc::MAP_FIXED, -1, 0) };
                assert_eq!(mapped as usize, second);
                std::thread::yield_now();
            }
            finished.store(true, Ordering::Release);
        });
        let output = vec![0xa5; len];
        let mut rejected = 0;
        start.wait();
        while !done.load(Ordering::Acquire) {
            if tinydroid_core::a64::jni::read_native_buffer(p as u64, len).is_none() { rejected += 1; }
            if !tinydroid_core::a64::jni::write_native_buffer(p as u64, &output) { rejected += 1; }
        }
        changer.join().unwrap();
        assert!(rejected > 0, "the guard did not observe a concurrent unmapped page");
        assert_eq!(unsafe { libc::mprotect(p, page, libc::PROT_READ | libc::PROT_WRITE) }, 0);
        assert!(tinydroid_core::a64::jni::write_native_buffer(p as u64, &output));
        assert_eq!(tinydroid_core::a64::jni::read_native_buffer(p as u64, len), Some(output));
        assert_eq!(unsafe { libc::munmap(p, len) }, 0);
    }

    #[test]
    fn interpreter_atomic_fault() {
        init();
        assert!(std::arch::is_x86_feature_detected!("cmpxchg16b"));
        let page = unsafe { libc::sysconf(libc::_SC_PAGESIZE) } as usize;
        let p = unsafe { libc::mmap(std::ptr::null_mut(), page, libc::PROT_READ | libc::PROT_WRITE, libc::MAP_PRIVATE | libc::MAP_ANON, -1, 0) };
        assert_ne!(p, libc::MAP_FAILED);
        let words = p.cast::<[u64; 2]>();
        let code = [0xf8220020u32, 0x48227c24]; // ldadd x2, x0, [x1]; casp x2, x3, x4, x5, [x1]
        for (slot, expected) in [(0, [16, 20]), (1, [30, 40])] {
            let pc = (&code[slot]) as *const u32 as u64;
            let mut cpu = Cpu::default();
            cpu.pc = pc;
            cpu.x[..6].copy_from_slice(&[99, p as u64, 8, 20, 30, 40]);
            let before = cpu.x;
            assert_eq!(unsafe { libc::mprotect(p, page, libc::PROT_READ | libc::PROT_WRITE) }, 0);
            unsafe { words.write([8, 20]); }
            assert_eq!(unsafe { libc::mprotect(p, page, libc::PROT_READ) }, 0);
            assert_eq!(cpu.interpret(1), (Stop::Fault(p as u64), 1));
            assert_eq!(cpu.pc, pc);
            assert_eq!(cpu.x, before);
            assert_eq!(unsafe { words.read() }, [8, 20]);
            assert_eq!(unsafe { libc::mprotect(p, page, libc::PROT_READ | libc::PROT_WRITE) }, 0);
            assert_eq!(cpu.interpret(1), (Stop::Budget, 1));
            assert_eq!(unsafe { words.read() }, expected);
            assert_eq!(cpu.x[if slot == 0 { 0 } else { 2 }], 8);
        }
        assert_eq!(unsafe { libc::munmap(p, page) }, 0);
    }

    #[test]
    fn guest_signal_stack() {
        use tinydroid_core::{a64::{proc::Ctx, signal}, vm::Vm};
        init();
        let mut vm = Vm::new(Box::new(crate::H {
            data: String::new(), shelf: None, t0: std::time::Instant::now(),
            seen: Default::default(), quiet: 8,
            net: crate::net::Net::new(false, None), sound: Default::default(),
            view: crate::View::Nowhere, fonts: Default::default(),
        }));
        let code = [0xf9400020u32]; // ldr x0,[x1]
        let pc = code.as_ptr() as u64;
        vm.proc().sigs.insert(signal::SEGV, [pc, 0x0c00_0000, pc, 0]);
        let p = unsafe { libc::mmap(std::ptr::null_mut(), 8192, 3, libc::MAP_PRIVATE | libc::MAP_ANON, -1, 0) };
        assert_ne!(p, libc::MAP_FAILED);
        let mut c = Ctx::new(Cpu::default(), 1);
        c.cpu.pc = pc;
        c.cpu.sp = 32;
        c.cpu.x[0] = 42;
        c.cpu.x[1] = 0;
        let (stop, _) = c.cpu.interpret(1);
        assert_eq!(stop, Stop::Fault(0));
        assert_eq!(signal::fault(&mut vm, &mut c, &stop), None);
        c.altstack = (p as u64, 4096);
        assert_eq!(signal::fault(&mut vm, &mut c, &stop), None);
        c.altstack = (p as u64, 8192);
        assert_eq!(unsafe { libc::mprotect(p, 4096, libc::PROT_READ) }, 0);
        assert_eq!(signal::fault(&mut vm, &mut c, &stop), None);
        assert_eq!((c.cpu.sp, c.cpu.x[0]), (32, 42));
        assert_eq!(unsafe { libc::mprotect(p, 4096, 3) }, 0);
        assert!(signal::fault(&mut vm, &mut c, &stop).is_some());
        assert_eq!(c.cpu.x[0], signal::SEGV as u64);
        assert!((p as u64..p as u64 + 8192).contains(&c.cpu.sp));
        signal::finish(&mut c);
        assert_eq!((c.cpu.pc, c.cpu.sp, c.cpu.x[0]), (pc, 32, 42));
        assert_eq!(unsafe { libc::munmap(p, 8192) }, 0);
    }

    #[test]
    fn clear_tid_after_mapping_changes() {
        use tinydroid_core::a64::trap::clear_tid;
        init();
        let p = unsafe { libc::mmap(std::ptr::null_mut(), 4096, 3, libc::MAP_PRIVATE | libc::MAP_ANON, -1, 0) };
        assert_ne!(p, libc::MAP_FAILED);
        let tid = p.cast::<u32>();
        unsafe { tid.write(42); }
        assert_eq!(unsafe { libc::mprotect(p, 4096, libc::PROT_READ) }, 0);
        assert!(!clear_tid(p as u64));
        assert_eq!(unsafe { tid.read() }, 42);
        assert_eq!(unsafe { libc::mprotect(p, 4096, 3) }, 0);
        assert!(clear_tid(p as u64));
        assert_eq!(unsafe { tid.read() }, 0);
        assert_eq!(unsafe { libc::munmap(p, 4096) }, 0);
        assert!(!clear_tid(p as u64), "unmapped clear-tid address must not fault the host");
        assert!(!clear_tid(0));
    }

    #[test]
    fn hardware_buffer_handles_validate_and_balance_acquires() {
        init();
        use tinydroid_core::a64::pict::{acquire_hard, hard_handle_valid, held, raw_hard, release_hard};
        use tinydroid_core::fw::hard::{Hard, RGBA};
        assert!(!hard_handle_valid(1));
        assert!(held(1).is_err());
        assert!(tinydroid_core::a64::pict::desc(1).is_err());
        let page = unsafe { libc::mmap(std::ptr::null_mut(), 4096, 3, libc::MAP_PRIVATE | libc::MAP_ANON, -1, 0) };
        assert_ne!(page, libc::MAP_FAILED);
        unsafe {
            let b = page.cast::<u8>();
            b.copy_from_nonoverlapping(2u32.to_le_bytes().as_ptr(), 4);
            b.add(4).copy_from_nonoverlapping(3u32.to_le_bytes().as_ptr(), 4);
            b.add(8).copy_from_nonoverlapping(1u32.to_le_bytes().as_ptr(), 4);
            b.add(12).copy_from_nonoverlapping(1u32.to_le_bytes().as_ptr(), 4);
            b.add(16).copy_from_nonoverlapping(7u64.to_le_bytes().as_ptr(), 8);
        }
        assert_eq!(tinydroid_core::a64::pict::desc(page as u64).ok(), Some((2, 3, 1, 1, 7)));
        assert_eq!(unsafe { libc::mprotect(page, 4096, libc::PROT_NONE) }, 0);
        assert!(tinydroid_core::a64::pict::desc(page as u64).is_err());
        assert_eq!(unsafe { libc::munmap(page, 4096) }, 0);
        assert!(acquire_hard(u64::MAX).is_err());
        let h = raw_hard(Hard::new(2, 2, 1, RGBA, 0).unwrap());
        assert!(hard_handle_valid(h));
        drop(held(h).ok().unwrap());
        assert!(acquire_hard(h).is_ok());
        assert!(release_hard(h).is_ok());
        assert!(hard_handle_valid(h));
        assert!(release_hard(h).is_ok());
        assert!(!hard_handle_valid(h));
        assert!(held(h).is_err());
    }

    #[test]
    fn ndk_window_handles_reject_unregistered_guest_values() {
        assert!(!tinydroid_core::a64::ndk::window_handle_valid(1));
        assert!(!tinydroid_core::a64::ndk::window_handle_valid(u64::MAX));
        assert!(tinydroid_core::a64::ndk::window_surface(1).is_none());
        assert_eq!(tinydroid_core::a64::ndk::window_size(u64::MAX), (0, 0));
    }

    #[test]
    fn ndk_asset_handles_reject_unregistered_guest_values() {
        assert!(!tinydroid_core::a64::ndk::asset_handle_valid(1));
        assert!(!tinydroid_core::a64::ndk::asset_handle_valid(u64::MAX));
        assert!(!tinydroid_core::a64::ndk::asset_dir_handle_valid(1));
        assert!(!tinydroid_core::a64::ndk::asset_dir_handle_valid(u64::MAX));
    }

    #[test]
    fn jni_elf_lookup_rejects_unmapped_guest_header() {
        init();
        assert_eq!(tinydroid_core::a64::jni::lookup(1, "JNI_OnLoad"), None);
        assert_eq!(tinydroid_core::a64::jni::lookup(u64::MAX, "JNI_OnLoad"), None);
    }

    #[test]
    fn child_exec_arguments_fault() {
        use tinydroid_core::a64::child::exec_arguments;
        init();
        let page = unsafe { libc::sysconf(libc::_SC_PAGESIZE) } as usize;
        let p = unsafe { libc::mmap(std::ptr::null_mut(), 2 * page, 3, libc::MAP_PRIVATE | libc::MAP_ANON, -1, 0) }.cast::<u8>();
        assert_ne!(p.cast(), libc::MAP_FAILED);
        let edge = unsafe { p.add(page) };
        assert_eq!(unsafe { libc::mprotect(edge.cast(), page, libc::PROT_NONE) }, 0);
        let path = c"/system/bin/true".as_ptr() as u64;
        let arg = c"true".as_ptr() as u64;
        let env = c"LANG=C".as_ptr() as u64;
        let argv = [arg, 0u64];
        let envp = [env, 0u64];
        let expected = ("/system/bin/true".into(), vec!["true".into()], vec!["LANG=C".into()]);
        assert_eq!(exec_arguments(path, argv.as_ptr() as u64, envp.as_ptr() as u64), Ok(expected));
        assert_eq!(exec_arguments(path, 0, 0), Ok(("/system/bin/true".into(), vec![], vec![])));

        // The last pointer is complete, but its vector terminator is inaccessible.
        let short = unsafe { edge.sub(8).cast::<u64>() };
        unsafe { short.write(arg); }
        assert_eq!(exec_arguments(path, short as u64, 0), Err(14));
        assert_eq!(exec_arguments(path, 0, short as u64), Err(14));
        assert_eq!(exec_arguments(path, edge as u64 - 4, 0), Err(14));
        let text = unsafe { edge.sub(2) };
        unsafe { text.write(b'x'); text.add(1).write(b'y'); }
        let bad = [text as u64, 0];
        assert_eq!(exec_arguments(text as u64, 0, 0), Err(14));
        assert_eq!(exec_arguments(path, bad.as_ptr() as u64, 0), Err(14));
        unsafe { text.add(1).write(0); }
        assert_eq!(exec_arguments(path, 0, bad.as_ptr() as u64),
                   Ok(("/system/bin/true".into(), vec![], vec!["x".into()])));
        assert_eq!(unsafe { libc::munmap(p.cast(), 2 * page) }, 0);
    }

    #[test]
    fn jni_native_array_buffer_fault() {
        init();
        let page = unsafe { libc::sysconf(libc::_SC_PAGESIZE) } as usize;
        let p = unsafe { libc::mmap(std::ptr::null_mut(), 2 * page, 3, libc::MAP_PRIVATE | libc::MAP_ANON, -1, 0) }.cast::<u8>();
        assert_ne!(p.cast(), libc::MAP_FAILED);
        let edge = unsafe { p.add(page) };
        assert_eq!(unsafe { libc::mprotect(edge.cast(), page, libc::PROT_NONE) }, 0);
        unsafe { p.cast::<u64>().write_unaligned(0x1122_3344_5566_7788); }
        assert_eq!(tinydroid_core::a64::jni::read_native_values(p as u64, 1), Some(vec![0x1122_3344_5566_7788]));
        let valid = unsafe { edge.sub(4) };
        unsafe { valid.copy_from_nonoverlapping(b"JNI\0".as_ptr(), 4); }
        assert_eq!(tinydroid_core::a64::jni::read_native_buffer(valid as u64, 4), Some(vec![74, 78, 73, 0]));
        assert_eq!(tinydroid_core::a64::jni::read_native_values(valid as u64, 1), None);
        assert_eq!(tinydroid_core::a64::jni::read_native_values(edge as u64, 1), None);
        assert_eq!(tinydroid_core::a64::jni::read_native_values(u64::MAX, 0), Some(vec![]));
        assert_eq!(tinydroid_core::a64::jni::read_native_values(1, usize::MAX), None);
        assert_eq!(tinydroid_core::a64::jni::read_native_buffer(valid as u64, 8), None);
        assert_eq!(tinydroid_core::a64::jni::read_native_buffer(edge as u64, 1), None);
        assert_eq!(tinydroid_core::a64::hle::native_byte(p as u64).ok(), Some(0x88));
        assert!(tinydroid_core::a64::hle::native_byte(edge as u64).is_err());
        assert!(tinydroid_core::a64::hle::native_byte(u64::MAX).is_err());
        assert_eq!(tinydroid_core::a64::hle::native_string(valid as u64).ok().as_deref(), Some("JNI"));
        assert!(tinydroid_core::a64::hle::native_string(edge as u64).is_err());
        assert_eq!(tinydroid_core::a64::hle::put_property(p as u64 + 400, "value", 5).ok(), Some(4));
        assert_eq!(tinydroid_core::a64::jni::read_native_buffer(p as u64 + 400, 5), Some(b"valu\0".to_vec()));
        assert!(tinydroid_core::a64::hle::put_property(edge as u64, "value", 5).is_err());
        assert_eq!(tinydroid_core::a64::hle::native_range(p as u64, 2).ok(), Some(vec![0x88, 0x77]));
        assert!(tinydroid_core::a64::hle::native_range(edge as u64, 1).is_err());
        assert!(tinydroid_core::a64::hle::native_write(edge as u64, b"x").is_err());
        assert!(tinydroid_core::a64::hle::native_write(p as u64 + 384, b"ok").is_ok());
        assert_eq!(tinydroid_core::a64::jni::read_native_string(valid as u64).as_deref(), Some("JNI"));
        assert_eq!(tinydroid_core::a64::parts::read_native_cstr(valid as u64).ok().as_deref(), Some("JNI"));
        assert_eq!(tinydroid_core::a64::hle::printf_string(valid as u64, -1).ok().as_deref(), Some("JNI"));
        assert_eq!(tinydroid_core::a64::hle::printf_string(valid as u64, 2).ok().as_deref(), Some("JN"));
        assert_eq!(tinydroid_core::a64::parts::read_native_pair(valid as u64).ok(), Some(*b"JN"));
        assert_eq!(tinydroid_core::fw::read_guest_buffer(p as u64 + 240, 4), Some(vec![0, 0, 0, 0]));
        assert!(tinydroid_core::fw::write_guest_buffer(p as u64 + 240, b"buf!"));
        assert_eq!(tinydroid_core::fw::read_guest_buffer(p as u64 + 240, 4), Some(b"buf!".to_vec()));
        assert_eq!(tinydroid_core::fw::read_guest_buffer(edge as u64 - 4, 8), None);
        assert!(!tinydroid_core::fw::write_guest_buffer(edge as u64 - 4, b"crossing"));
        let wide = unsafe { p.add(128) };
        unsafe { (wide as *mut u16).write_unaligned(65); (wide.add(2) as *mut u16).write_unaligned(66); }
        assert_eq!(tinydroid_core::a64::parts::read_native_utf16(wide as u64, 2).ok(), Some(vec![65, 66]));
        let badwide = unsafe { edge.sub(2) };
        unsafe { (badwide as *mut u16).write_unaligned(65); }
        assert!(tinydroid_core::a64::parts::read_native_utf16(badwide as u64, 2).is_err());
        unsafe { valid.copy_from_nonoverlapping(b"JNI\0".as_ptr(), 4); }
        let log = unsafe { p.add(256) };
        let tag = unsafe { p.add(320) };
        let message = unsafe { p.add(328) };
        unsafe {
            log.add(12).cast::<i32>().write_unaligned(4);
            log.add(16).cast::<u64>().write_unaligned(tag as u64);
            log.add(40).cast::<u64>().write_unaligned(message as u64);
            tag.copy_from_nonoverlapping(b"tag\0".as_ptr(), 4);
            message.copy_from_nonoverlapping(b"msg\0".as_ptr(), 4);
        }
        assert_eq!(tinydroid_core::a64::parts::read_native_log_message(log as u64).ok(), Some((4, "tag".into(), "msg".into())));
        let unterminated = unsafe { edge.sub(1) };
        unsafe { unterminated.write(b'x'); }
        assert_eq!(tinydroid_core::a64::jni::read_native_string(unterminated as u64), None);
        assert!(tinydroid_core::a64::hle::printf_string(unterminated as u64, -1).is_err());
        assert!(tinydroid_core::a64::parts::read_native_pair(unterminated as u64).is_err());
        unsafe { log.add(40).cast::<u64>().write_unaligned(unterminated as u64); }
        assert!(tinydroid_core::a64::parts::read_native_log_message(log as u64).is_err());
        assert!(tinydroid_core::a64::parts::write_native_u32(p as u64 + 80, 0x1234));
        assert_eq!(tinydroid_core::a64::jni::read_native_values(p as u64 + 80, 1), Some(vec![0x1234]));
        assert!(tinydroid_core::a64::parts::write_native_u64(p as u64 + 88, 0x1122_3344_5566_7788));
        assert_eq!(tinydroid_core::a64::jni::read_native_values(p as u64 + 88, 1), Some(vec![0x1122_3344_5566_7788]));
        assert!(!tinydroid_core::a64::parts::write_native_u32(edge as u64 - 1, 0x1234));
        assert!(!tinydroid_core::a64::parts::write_native_u64(edge as u64 - 4, 0x1122_3344_5566_7788));
        assert!(tinydroid_core::a64::ndk::write_native_u32_at(p as u64, 200, 0x1234));
        assert_eq!(tinydroid_core::a64::jni::read_native_values(p as u64 + 200, 1), Some(vec![0x1234]));
        assert!(tinydroid_core::a64::ndk::write_native_u64_at(p as u64, 208, 0x1122_3344_5566_7788));
        assert_eq!(tinydroid_core::a64::jni::read_native_values(p as u64 + 208, 1), Some(vec![0x1122_3344_5566_7788]));
        assert!(!tinydroid_core::a64::ndk::write_native_u32_at(u64::MAX - 1, 4, 0x1234));
        assert!(!tinydroid_core::a64::ndk::write_native_u64_at(u64::MAX - 4, 8, 0x1234));
        let words = p as u64 + 160;
        assert!(tinydroid_core::a64::ndk::write_native_words(words, &[7, 8, 9]));
        assert_eq!(tinydroid_core::a64::jni::read_native_values(words, 3), Some(vec![7, 8, 9]));
        assert_eq!(tinydroid_core::a64::ndk::read_native_words(words, 3), Some(vec![7, 8, 9]));
        assert_eq!(tinydroid_core::a64::ndk::read_native_words(edge as u64 - 8, 2), None);
        assert_eq!(tinydroid_core::a64::ndk::read_native_words(1, usize::MAX), None);
        assert!(!tinydroid_core::a64::ndk::write_native_words(edge as u64 - 8, &[10, 11]));
        unsafe { unterminated.write(0); }
        assert_eq!(unsafe { libc::mprotect(p.cast(), page, libc::PROT_READ) }, 0);
        assert!(!tinydroid_core::a64::jni::write_native_buffer(valid as u64, b"nope"));
        assert!(!tinydroid_core::a64::jni::write_native_buffer(valid as u64, b"crossing"));
        assert_eq!(tinydroid_core::a64::jni::read_native_buffer(valid as u64, 4), Some(vec![74, 78, 73, 0]));
        assert_eq!(unsafe { libc::munmap(p.cast(), 2 * page) }, 0);
    }

    #[test]
    fn jni_native_va_fault() {
        init();
        let page = unsafe { libc::sysconf(libc::_SC_PAGESIZE) } as usize;
        let p = unsafe { libc::mmap(std::ptr::null_mut(), 2 * page, 3, libc::MAP_PRIVATE | libc::MAP_ANON, -1, 0) }.cast::<u8>();
        assert_ne!(p.cast(), libc::MAP_FAILED);
        let edge = unsafe { p.add(page) };
        assert_eq!(unsafe { libc::mprotect(edge.cast(), page, libc::PROT_NONE) }, 0);
        let va = p.cast::<u64>();
        unsafe {
            va.write_unaligned(p as u64 + 768);
            va.add(1).write_unaligned(p as u64 + 272);
            va.add(2).write_unaligned(p as u64 + 544);
            va.add(3).write_unaligned((( -32i32 as u32 as u64) << 32) | (-16i32 as u32 as u64));
            (p.add(256) as *mut u64).write_unaligned(11);
            (p.add(264) as *mut u64).write_unaligned(12);
            (p.add(512) as *mut u64).write_unaligned(13);
            (p.add(528) as *mut u64).write_unaligned(16);
            (p.add(768) as *mut u64).write_unaligned(14);
            (p.add(776) as *mut u64).write_unaligned(15);
        }
        assert_eq!(tinydroid_core::a64::jni::read_native_va(p as u64, b"IIIDFD"), Some(vec![11, 12, 14, 13, 16, 15]));
        let Ok(mut args) = tinydroid_core::a64::hle::Va::list_guarded(p as u64) else { panic!("valid va_list rejected"); };
        assert_eq!(args.i(), 11);
        assert_eq!(args.i(), 12);
        assert_eq!(args.d().to_bits(), 13);
        assert_eq!(args.i(), 14);
        assert_eq!(args.d().to_bits(), 16);
        assert_eq!(tinydroid_core::a64::jni::read_native_va(edge as u64 - 8, b"I"), None);
        assert!(tinydroid_core::a64::hle::Va::list_guarded(edge as u64 - 8).is_err());
        assert_eq!(tinydroid_core::a64::jni::read_native_va(u64::MAX, b""), Some(vec![]));
        unsafe { va.write_unaligned(edge as u64 - 4); }
        let Ok(mut bad_args) = tinydroid_core::a64::hle::Va::list_guarded(p as u64) else { panic!("valid va_list header rejected"); };
        assert!(tinydroid_core::a64::hle::printf("%d%d%d", &mut bad_args).is_err());
        unsafe {
            va.write_unaligned(edge as u64 - 4);
            va.add(1).write_unaligned(0);
            va.add(2).write_unaligned(0);
            va.add(3).write_unaligned(0);
        }
        assert_eq!(tinydroid_core::a64::jni::read_native_va(p as u64, b"I"), None);
        unsafe {
            va.add(3).write_unaligned(0x0000_0001_0000_0000);
        }
        assert_eq!(tinydroid_core::a64::jni::read_native_va(p as u64, b"I"), None);
        assert_eq!(unsafe { libc::munmap(p.cast(), 2 * page) }, 0);
    }

    #[test]
    fn jni_attach_args_fault() {
        init();
        let page = unsafe { libc::sysconf(libc::_SC_PAGESIZE) } as usize;
        let p = unsafe { libc::mmap(std::ptr::null_mut(), 2 * page, 3, libc::MAP_PRIVATE | libc::MAP_ANON, -1, 0) }.cast::<u8>();
        assert_ne!(p.cast(), libc::MAP_FAILED);
        let edge = unsafe { p.add(page) };
        unsafe { edge.sub(1).write(b'x'); }
        assert_eq!(unsafe { libc::mprotect(edge.cast(), page, libc::PROT_NONE) }, 0);
        let name = unsafe { p.add(64) };
        unsafe { name.copy_from_nonoverlapping(b"darwin-worker\0".as_ptr(), 14); }
        let args = unsafe { p.add(128).cast::<u64>() };
        unsafe { args.write_unaligned(0x0001_0006); args.add(1).write_unaligned(name as u64); }
        assert_eq!(tinydroid_core::a64::jni::read_attach_name(args as u64).as_deref(), Some("darwin-worker"));
        assert_eq!(tinydroid_core::a64::jni::read_attach_name(0).as_deref(), Some(""));
        assert_eq!(tinydroid_core::a64::jni::read_attach_name(edge as u64 - 8), None);
        unsafe { args.add(1).write_unaligned(edge as u64 - 1); }
        assert_eq!(tinydroid_core::a64::jni::read_attach_name(args as u64), None);
        assert_eq!(unsafe { libc::munmap(p.cast(), 2 * page) }, 0);
    }

    #[test]
    fn jni_method_id_fault() {
        init();
        let page = unsafe { libc::sysconf(libc::_SC_PAGESIZE) } as usize;
        let p = unsafe { libc::mmap(std::ptr::null_mut(), 2 * page, 3, libc::MAP_PRIVATE | libc::MAP_ANON, -1, 0) }.cast::<u8>();
        assert_ne!(p.cast(), libc::MAP_FAILED);
        let edge = unsafe { p.add(page) };
        assert_eq!(unsafe { libc::mprotect(edge.cast(), page, libc::PROT_NONE) }, 0);
        unsafe {
            (p.add(40) as *mut u32).write_unaligned(0x1234_5678);
            (p.add(44) as *mut u32).write_unaligned(0x4d49_4421);
        }
        assert_eq!(tinydroid_core::a64::jni::read_native_method_id(p as u64), Some(0x1234_5678));
        assert_eq!(tinydroid_core::a64::jni::read_native_method_id(p as u64 + 1), None);
        assert_eq!(tinydroid_core::a64::jni::read_native_method_id(edge as u64), None);
        assert_eq!(tinydroid_core::a64::jni::read_native_method_id(u64::MAX - 15), None);
        unsafe { (p.add(44) as *mut u32).write_unaligned(0); }
        assert_eq!(tinydroid_core::a64::jni::read_native_method_id(p as u64), None);
        assert_eq!(unsafe { libc::munmap(p.cast(), 2 * page) }, 0);
    }

}
