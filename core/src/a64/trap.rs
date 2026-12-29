//! Faults that are nobody's. Native code of an app may touch memory that is not there or jump to
//! where nothing is; that has to stop the code, not this process. Whoever runs such code does it
//! inside of `guard`. The host's fault handler first asks everybody who may bring the page
//! (ghost.rs, cold.rs), then `fault`, which changes the registers so that the handler returns to
//! the place where `guard` was called.
//!
//! Only frames of the interpreter and of simple functions lie in between, which own nothing.
use crate::vm::{NRes, NativeFn, Trap, Vm, A};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

/// Registers at the place of a fault, those for numbers in the order that the processor gives them.
#[cfg(target_arch = "x86_64")]
pub struct Regs { pub gp: [u64; 16], pub ip: u64, pub flags: u64, pub xmm: *const [u64; 2] }
#[cfg(target_arch = "x86_64")]
use super::jit::{me, HANDS};
#[cfg(not(target_arch = "x86_64"))]
const HANDS: usize = 1;
#[cfg(not(target_arch = "x86_64"))]
fn me() -> usize { 0 }
/// A place of its own for each thread that runs native code: its number as a hand. Tests run side by side, each one with a first hand of its own.
#[cfg(not(test))]
pub(super) const PLACES: usize = HANDS;
#[cfg(not(test))]
#[inline(always)]
pub(super) fn mine() -> usize { me() }
#[cfg(test)]
pub(super) const PLACES: usize = 512;
#[cfg(test)]
pub(super) fn mine() -> usize { static NEXT: AtomicU64 = AtomicU64::new(0); thread_local! { static ME: usize = NEXT.fetch_add(1, Relaxed) as usize % PLACES; } ME.with(|m| *m) }
/// The address of the last fault that somebody took, for each thread that runs native code
static AT: [AtomicU64; PLACES] = [const { AtomicU64::new(0) }; PLACES];
/// Where the stack of the innermost `guard` is; 0 without one
#[allow(dead_code)]
static LAND: [AtomicU64; PLACES] = [const { AtomicU64::new(0) }; PLACES];
pub fn address() -> u64 { AT[mine()].load(Relaxed) }

#[cfg(all(target_arch = "x86_64", not(target_os = "macos")))]
const FELL: u64 = 0x6661_6c6c_656e_2121;
#[cfg(all(target_arch = "x86_64", not(target_os = "macos")))]
extern "sysv64" { fn tinydroid_guard(f: extern "sysv64" fn(u64, u64) -> u64, a: u64, b: u64, save: *const AtomicU64) -> u64; fn tinydroid_guard1(f: extern "C" fn(u64) -> u64, a: u64, b: u64, save: *const AtomicU64) -> u64; fn tinydroid_land(); }
// Windows asks the frames on a stack one after the other, the innermost first. Whoever runs inside of a guard, the driver of a graphics card, say, has had his chance
// to help himself when it comes to this one (`tinydroid_fell` in the host's win/code.rs). For that it has to know what lies on the stack here.
#[cfg(all(target_arch = "x86_64", windows))]
core::arch::global_asm!(
    ".globl tinydroid_guard", ".def tinydroid_guard", ".scl 2", ".type 32", ".endef", ".seh_proc tinydroid_guard", "tinydroid_guard:",
    "push rbp", ".seh_pushreg rbp", "push rbx", ".seh_pushreg rbx", "push r12", ".seh_pushreg r12", "push r13", ".seh_pushreg r13",
    "push r14", ".seh_pushreg r14", "push r15", ".seh_pushreg r15", "push rcx", ".seh_stackalloc 8",
    ".seh_handler tinydroid_fell, @except", ".seh_endprologue",
    // (the nop: a way back that lies at `tinydroid_land` would count as part of the end)
    "mov [rcx], rsp", "mov rax, rdi", "mov rdi, rsi", "mov rsi, rdx", "call rax", "nop",
    ".globl tinydroid_land", "tinydroid_land:",
    "pop rcx", "pop r15", "pop r14", "pop r13", "pop r12", "pop rbx", "pop rbp", "ret",
    ".seh_endproc",
);
#[cfg(all(target_arch = "x86_64", not(windows), not(target_os = "macos")))]
core::arch::global_asm!(
    ".globl tinydroid_guard", "tinydroid_guard:",
    "push rbp", "push rbx", "push r12", "push r13", "push r14", "push r15", "push rcx",
    "mov [rcx], rsp", "mov rax, rdi", "mov rdi, rsi", "mov rsi, rdx", "call rax",
    ".globl tinydroid_land", "tinydroid_land:",
    "pop rcx", "pop r15", "pop r14", "pop r13", "pop r12", "pop rbx", "pop rbp", "ret",
);
// The same for a function of the system's own kind with one argument: where the kinds differ, nobody has to save ten registers for numbers once more
#[cfg(all(target_arch = "x86_64", not(windows), not(target_os = "macos")))]
core::arch::global_asm!(".globl tinydroid_guard1", "tinydroid_guard1:", "jmp tinydroid_guard");
#[cfg(all(target_arch = "x86_64", windows))]
core::arch::global_asm!(
    ".globl tinydroid_guard1", ".def tinydroid_guard1", ".scl 2", ".type 32", ".endef", ".seh_proc tinydroid_guard1", "tinydroid_guard1:",
    "push rbp", ".seh_pushreg rbp", "push rbx", ".seh_pushreg rbx", "push r12", ".seh_pushreg r12", "push r13", ".seh_pushreg r13",
    "push r14", ".seh_pushreg r14", "push r15", ".seh_pushreg r15", "push rcx", ".seh_stackalloc 8", "mov [rcx], rsp", "sub rsp, 32", ".seh_stackalloc 32",
    ".seh_handler tinydroid_fell, @except", ".seh_endprologue",
    // (whoever falls comes back at `tinydroid_land`, where the 32 bytes are not on the stack any more)
    "mov rcx, rsi", "call rdi", "nop",
    "add rsp, 32", "pop rcx", "pop r15", "pop r14", "pop r13", "pop r12", "pop rbx", "pop rbp", "ret",
    ".seh_endproc",
);
/// f(a, b), or None if that touched memory that is not there: then `address` says which.
#[cfg(all(target_arch = "x86_64", not(target_os = "macos")))]
pub fn guard(f: extern "sysv64" fn(u64, u64) -> u64, a: u64, b: u64) -> Option<u64> {
    let land = &LAND[mine()];
    let old = land.load(Relaxed);
    let r = unsafe { tinydroid_guard(f, a, b, land) };
    land.store(old, Relaxed);
    if r == FELL { None } else { Some(r) }
}

// ---- panics ----
// A place in a list that does not exist, a number that does not fit: `catch` and `method` stop that, too, where the program was built to unwind. It
// happens inside of the function that they call, because nothing unwinds through code that has no tables for it.
/// What the panic said that was stopped last
static SAID: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());
/// How many wait for a panic, for each thread that runs native code
static HELD: [AtomicU64; PLACES] = [const { AtomicU64::new(0) }; PLACES];
/// The first question of whoever is told about a panic: does somebody wait for one of this thread? If not it has to end the program: a thread that ends
/// alone leaves a device that stands still.
pub fn heard(i: &dyn std::fmt::Display) -> bool {
    if !cfg!(panic = "unwind") || HELD[mine()].load(Relaxed) == 0 && !TRIED.with(|t| t.get()) { return false; }
    *SAID.lock().unwrap_or_else(|e| e.into_inner()) = i.to_string().replace("panicked at", "panic at").replace('\n', " ");
    true
}
/// What a panic said that made `catch` or `method` answer None; empty: it was a fault
pub fn said() -> String { std::mem::take(&mut SAID.lock().unwrap_or_else(|e| e.into_inner())) }
thread_local! { static TRIED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }
/// The same for a thread that helps, whichever it is: it runs no native code and has no number in the lists above, or shares one with the first thread. None: a panic
pub fn tried<T>(f: impl FnOnce() -> T) -> Option<T> {
    let old = TRIED.with(|t| t.replace(true));
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f));
    TRIED.with(|t| t.set(old));
    r.ok()
}
#[inline(always)]
fn held<T>(_k: usize, f: impl FnOnce() -> T) -> Option<T> {
    #[cfg(not(panic = "unwind"))]
    return Some(f());
    #[cfg(panic = "unwind")]
    {
        let h = &HELD[_k];
        let old = h.load(Relaxed);
        h.store(old + 1, Relaxed);
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f));
        h.store(old, Relaxed);
        r.ok()
    }
}

/// Any function in a guard. What it owns when it falls is lost.
#[cfg(all(target_arch = "x86_64", not(target_os = "macos")))]
pub fn catch<T>(f: impl FnOnce() -> T) -> Option<T> {
    #[repr(C)]
    struct D<F, T>(Option<F>, Option<T>, usize);
    // a function of this kind that calls nothing may use memory below its stack, which Windows overwrites with every fault that somebody helps with
    #[inline(never)]
    fn call<T, F: FnOnce() -> T>(f: F, k: usize) -> Option<T> { held(k, f) }
    extern "sysv64" fn go<T, F: FnOnce() -> T>(d: u64, _: u64) -> u64 { let d = unsafe { &mut *(d as *mut D<F, T>) }; let f = d.0.take().unwrap(); d.1 = call(f, d.2); 0 }
    let k = mine();
    let mut d = D(Some(f), None, k);
    fn of<T, F: FnOnce() -> T>(_: &D<F, T>) -> extern "sysv64" fn(u64, u64) -> u64 { go::<T, F> }
    let old = HELD[k].load(Relaxed);
    let r = guard(of(&d), &mut d as *mut _ as u64, 0);
    // a fault goes past those who count
    HELD[k].store(old, Relaxed);
    r?;
    d.1
}
/// The same for a method that Java calls, thousands of times for each picture. None: it fell.
#[cfg(all(target_arch = "x86_64", not(target_os = "macos")))]
#[inline(always)]
pub fn method(f: NativeFn, vm: &mut Vm, a: A) -> Option<NRes> {
    struct D(NativeFn, *mut Vm, A, usize, u64, Option<Trap>);
    extern "C" fn go(d: u64) -> u64 { let d = unsafe { &mut *(d as *mut D) }; match held(d.3, || (d.0)(unsafe { &mut *d.1 }, d.2)) { Some(Ok(v)) => { d.4 = v; 0 } Some(Err(e)) => { d.5 = Some(e); 1 } None => FELL } }
    let k = mine();
    let mut d = D(f, vm, a, k, 0, None);
    let (land, h) = (&LAND[k], &HELD[k]);
    let (old, n) = (land.load(Relaxed), h.load(Relaxed));
    let r = unsafe { tinydroid_guard1(go, &mut d as *mut D as u64, 0, land) };
    land.store(old, Relaxed);
    match r { 0 => Some(Ok(d.4)), 1 => Some(Err(d.5.take().unwrap())), _ => { h.store(n, Relaxed); None } }
}
#[cfg(not(target_arch = "x86_64"))]
#[inline(always)]
pub fn method(f: NativeFn, vm: &mut Vm, a: A) -> Option<NRes> { Some(f(vm, a)) }
#[cfg(not(target_arch = "x86_64"))]
pub fn catch<T>(f: impl FnOnce() -> T) -> Option<T> { Some(f()) }

// Darwin does not unwind broad guards on hardware faults.
#[cfg(all(target_arch = "x86_64", target_os = "macos"))]
pub fn guard(f: extern "sysv64" fn(u64, u64) -> u64, a: u64, b: u64) -> Option<u64> { Some(f(a, b)) }
#[cfg(all(target_arch = "x86_64", target_os = "macos"))]
pub fn method(f: NativeFn, vm: &mut Vm, a: A) -> Option<NRes> { held(mine(), || f(vm, a)) }
#[cfg(all(target_arch = "x86_64", target_os = "macos"))]
pub fn catch<T>(f: impl FnOnce() -> T) -> Option<T> { held(mine(), f) }

/// Nobody could help with a fault at `a`. True if the registers now lead to where somebody waits for it.
#[cfg(all(target_arch = "x86_64", not(target_os = "macos")))]
pub fn fault(r: &mut Regs, a: u64) -> bool {
    let me = mine();
    if super::jit::fault(r) { AT[me].store(a, Relaxed); return true; }
    let l = LAND[me].load(Relaxed);
    // another thread has another stack
    if l == 0 || l.wrapping_sub(r.gp[4]) > 64 << 20 { return false; }
    AT[me].store(a, Relaxed);
    r.gp[4] = l;
    r.gp[0] = FELL;
    r.ip = tinydroid_land as usize as u64;
    r.flags &= !0x400;
    true
}

#[cfg(all(target_arch = "x86_64", target_os = "macos"))]
static FETCH: std::sync::OnceLock<unsafe extern "C" fn(u64) -> u64> = std::sync::OnceLock::new();

/// The host fetches one aligned word, returning a value above u32::MAX on a fault.
#[cfg(all(target_arch = "x86_64", target_os = "macos"))]
pub fn provide_fetch(read: unsafe extern "C" fn(u64) -> u64) { assert!(FETCH.set(read).is_ok()); }

/// Can these four bytes be read?
pub fn word(p: u64) -> Option<u32> {
    if p & 3 != 0 || p.wrapping_sub(0x1000) >= (1 << 47) - 0x1000 { return None; }
    #[cfg(all(target_arch = "x86_64", target_os = "macos"))]
    if let Some(read) = FETCH.get() { return u32::try_from(unsafe { read(p) }).ok(); }
    catch(|| unsafe { (p as usize as *const u32).read_volatile() })
}

#[cfg(all(target_arch = "x86_64", target_os = "macos"))]
type Data = unsafe fn(u64, *mut u8, usize, bool) -> u64;
#[cfg(all(target_arch = "x86_64", target_os = "macos"))]
pub(super) static DATA: std::sync::OnceLock<Data> = std::sync::OnceLock::new();

/// Register the host's guarded data access. Zero means success; otherwise the return
/// value is the fault address.
///
/// # Safety
/// The callback must limit each transfer to its specified width and direction
/// and must not dereference the host buffer beyond that transfer.
#[cfg(all(target_arch = "x86_64", target_os = "macos"))]
pub unsafe fn provide_data(access: Data) { assert!(DATA.set(access).is_ok()); }

#[cfg(all(target_arch = "x86_64", target_os = "macos"))]
type Cas = unsafe fn(u64, &mut [u64; 4], usize) -> u64;
#[cfg(all(target_arch = "x86_64", target_os = "macos"))]
pub(super) static CAS: std::sync::OnceLock<Cas> = std::sync::OnceLock::new();

/// Register guarded compare-exchange. The buffer holds expected and replacement
/// values (two words each). On success, the expected words receive the observed value.
/// A nonzero return reports a guest fault address.
///
/// # Safety
/// The callback must implement atomic compare-exchange for a naturally aligned
/// guest address of the requested width, or report a fault.
#[cfg(all(target_arch = "x86_64", target_os = "macos"))]
pub unsafe fn provide_cas(cas: Cas) { assert!(CAS.set(cas).is_ok()); }

/// Darwin does not catch arbitrary Rust frames. Probe each page through the
/// explicit guest access sites before passing a guest buffer to host code.
/// A locked compare-exchange with expected and replacement zero probes write
/// permission without changing the byte, even when the comparison fails.
#[cfg(all(target_arch = "x86_64", target_os = "macos"))]
pub(super) fn buffer(p: u64, n: u64, write: bool) -> bool {
    if n == 0 { return true; }
    let Some(end) = p.checked_add(n - 1) else { return false; };
    if p < 4096 || end >= 1 << 47 { return false; }
    let (Some(read), Some(cas)) = (DATA.get(), CAS.get()) else { return false; };
    let mut at = p;
    loop {
        let fault = if write { unsafe { cas(at, &mut [0; 4], 1) } }
            else { unsafe { read(at, &mut 0u8, 1, false) } };
        if fault != 0 { return false; }
        if at >> 12 == end >> 12 { return true; }
        at = (at | 4095) + 1;
    }
}

/// Clear the guest's thread ID with a fault-contained store. The mapping
/// may have changed since the address was registered.
#[cfg(all(target_arch = "x86_64", target_os = "macos"))]
pub fn clear_tid(p: u64) -> bool {
    if !(4096..=(1 << 47) - 4).contains(&p) { return false; }
    let mut zero = 0u32;
    DATA.get().is_some_and(|store| unsafe { store(p, (&mut zero as *mut u32).cast(), 4, true) == 0 })
}

/// Copy a NUL-terminated guest byte string without dereferencing the original
/// pointer in Rust, and without reading past its first terminator.
#[cfg(all(target_arch = "x86_64", target_os = "macos"))]
pub(super) fn string_bytes(p: u64, limit: usize) -> Option<Vec<u8>> {
    let access = DATA.get()?;
    let mut bytes = Vec::new();
    for i in 0..limit {
        let at = p.checked_add(i as u64)?;
        if !(4096..1 << 47).contains(&at) { return None; }
        let mut b = 0u8;
        if unsafe { access(at, &mut b, 1, false) } != 0 { return None; }
        if b == 0 { return Some(bytes); }
        bytes.push(b);
    }
    None
}

/// Copy between a host buffer and a guest address through the same fault sites
/// as the interpreter. Each individual access stays within one page.
#[cfg(all(target_arch = "x86_64", target_os = "macos"))]
fn transfer(p: u64, b: *mut u8, len: usize, write: bool) -> bool {
    if len == 0 { return true; }
    if p < 4096 || p.checked_add(len as u64).is_none_or(|e| e > 1 << 47) { return false; }
    let Some(access) = DATA.get() else { return false; };
    let mut i = 0;
    while i < len {
        let at = p + i as u64;
        let room = (len - i).min(4096 - (at as usize & 4095));
        let n = if room >= 16 { 16 } else { room.next_power_of_two() >> usize::from(!room.is_power_of_two()) };
        if unsafe { access(at, b.add(i), n, write) } != 0 { return false; }
        i += n;
    }
    true
}

#[cfg(all(target_arch = "x86_64", target_os = "macos"))]
pub(super) fn read_utf16(p: u64, n: usize) -> Option<Vec<u16>> {
    if n > 8 << 20 { return None; }
    let mut out = vec![0u16; n];
    transfer(p, out.as_mut_ptr().cast(), n * 2, false).then_some(out)
}

/// Preflight all destination pages; the stores are themselves guarded in case
/// the mapping changes after the preflight.
#[cfg(all(target_arch = "x86_64", target_os = "macos"))]
pub(crate) fn write_bytes(p: u64, b: &[u8]) -> bool {
    buffer(p, b.len() as u64, true) && transfer(p, b.as_ptr().cast_mut(), b.len(), true)
}

/// Stage a guest input buffer before changing any VM state.
#[cfg(all(target_arch = "x86_64", target_os = "macos"))]
pub(crate) fn read_bytes(p: u64, n: usize) -> Option<Vec<u8>> {
    if !buffer(p, n as u64, false) { return None; }
    let mut out = Vec::new();
    out.try_reserve_exact(n).ok()?;
    out.resize(n, 0);
    transfer(p, out.as_mut_ptr(), n, false).then_some(out)
}
