//! Pictures and shared memory for native code: AHardwareBuffer, ASharedMemory, ASurfaceTexture, AImageDecoder and what is left of
//! libjnigraphics. The things themselves are those of Java (fw/hard.rs, fw/view.rs, natives/io.rs).
use super::hle::*;
use super::jni::{deref, make, ready};
use super::proc::*;
use crate::fw::hard::{hard, Hard, RGBA, YUV};
use crate::gfx::image;
use crate::gfx::paint::*;
use crate::natives::io::{fd_int, shared, shared_prot, shared_size};
use crate::vm::*;
use std::rc::Rc;

fn put(p: u64, v: u32) -> Result<(), Trap> {
    if p == 0 { return Ok(()); }
    #[cfg(all(target_arch = "x86_64", target_os = "macos"))]
    if !super::jni::write_native_buffer(p, &v.to_le_bytes()) { return Err(Trap::New("Ljava/lang/IllegalArgumentException;", "Invalid native output pointer".into())); }
    #[cfg(not(all(target_arch = "x86_64", target_os = "macos")))]
    w32(p, v);
    Ok(())
}
fn put64(p: u64, v: u64) -> Result<(), Trap> {
    if p == 0 { return Ok(()); }
    #[cfg(all(target_arch = "x86_64", target_os = "macos"))]
    if !super::jni::write_native_buffer(p, &v.to_le_bytes()) { return Err(Trap::New("Ljava/lang/IllegalArgumentException;", "Invalid native output pointer".into())); }
    #[cfg(not(all(target_arch = "x86_64", target_os = "macos")))]
    w64(p, v);
    Ok(())
}
const fn no(e: i32) -> NRes { Ok(-e as i64 as u64) }
#[cfg(all(target_arch = "x86_64", target_os = "macos"))]
static HARD_HANDLES: std::sync::OnceLock<std::sync::Mutex<std::collections::HashMap<usize, usize>>> = std::sync::OnceLock::new();
#[doc(hidden)]
pub fn raw_hard(b: Rc<Hard>) -> u64 {
    let p = Rc::into_raw(b) as usize;
    #[cfg(all(target_arch = "x86_64", target_os = "macos"))]
    { *HARD_HANDLES.get_or_init(Default::default).lock().unwrap().entry(p).or_default() += 1; }
    p as u64
}
/// The HardwareBuffer that native code means, held once more.
pub fn held(h: u64) -> Result<Rc<Hard>, Trap> {
    if h == 0 { return Err(Trap::New("Ljava/lang/IllegalArgumentException;", "Null HardwareBuffer handle".into())); }
    #[cfg(all(target_arch = "x86_64", target_os = "macos"))]
    {
        let mut handles = HARD_HANDLES.get_or_init(Default::default).lock().unwrap();
        if !handles.contains_key(&(h as usize)) { return Err(Trap::New("Ljava/lang/IllegalArgumentException;", "Invalid HardwareBuffer handle".into())); }
        let p = h as usize as *const Hard;
        unsafe { Rc::increment_strong_count(p); return Ok(Rc::from_raw(p)); }
    }
    #[cfg(not(all(target_arch = "x86_64", target_os = "macos")))]
    { let p = h as usize as *const Hard; unsafe { Rc::increment_strong_count(p); Ok(Rc::from_raw(p)) } }
}
#[doc(hidden)]
pub fn acquire_hard(h: u64) -> Result<(), Trap> {
    if h == 0 { return Err(Trap::New("Ljava/lang/IllegalArgumentException;", "Null HardwareBuffer handle".into())); }
    #[cfg(all(target_arch = "x86_64", target_os = "macos"))]
    {
        let mut handles = HARD_HANDLES.get_or_init(Default::default).lock().unwrap();
        let Some(count) = handles.get_mut(&(h as usize)) else { return Err(Trap::New("Ljava/lang/IllegalArgumentException;", "Invalid HardwareBuffer handle".into())); };
        *count += 1;
    }
    unsafe { Rc::increment_strong_count(h as usize as *const Hard); }
    Ok(())
}
#[doc(hidden)]
pub fn hard_handle_valid(h: u64) -> bool {
    #[cfg(all(target_arch = "x86_64", target_os = "macos"))]
    { HARD_HANDLES.get_or_init(Default::default).lock().unwrap().contains_key(&(h as usize)) }
    #[cfg(not(all(target_arch = "x86_64", target_os = "macos")))]
    { h != 0 }
}
fn at(h: u64) -> Result<&'static Hard, Trap> {
    #[cfg(all(target_arch = "x86_64", target_os = "macos"))]
    if !hard_handle_valid(h) { return Err(Trap::New("Ljava/lang/IllegalArgumentException;", "Invalid HardwareBuffer handle".into())); }
    if h == 0 { return Err(Trap::New("Ljava/lang/IllegalArgumentException;", "Null HardwareBuffer handle".into())); }
    Ok(unsafe { &*(h as usize as *const Hard) })
}
#[doc(hidden)]
pub fn release_hard(h: u64) -> Result<(), Trap> {
    if h == 0 { return Ok(()); }
    #[cfg(all(target_arch = "x86_64", target_os = "macos"))]
    {
        let mut handles = HARD_HANDLES.get_or_init(Default::default).lock().unwrap();
        let Some(count) = handles.get_mut(&(h as usize)) else { return Err(Trap::New("Ljava/lang/IllegalArgumentException;", "Invalid HardwareBuffer handle".into())); };
        *count -= 1;
        if *count == 0 { handles.remove(&(h as usize)); }
    }
    unsafe { drop(Rc::from_raw(h as usize as *const Hard)); }
    Ok(())
}
/// AHardwareBuffer_Desc: width, height, layers, format, usage, pixels from line to line
#[doc(hidden)]
pub fn desc(p: u64) -> Result<(i32, i32, i32, i32, u64), Trap> {
    #[cfg(all(target_arch = "x86_64", target_os = "macos"))]
    {
        let b = super::jni::read_native_buffer(p, 24).ok_or_else(|| Trap::New("Ljava/lang/IllegalArgumentException;", "Invalid AHardwareBuffer descriptor".into()))?;
        let u32at = |i: usize| u32::from_le_bytes(b[i..i + 4].try_into().unwrap());
        Ok((u32at(0) as i32, u32at(4) as i32, u32at(8) as i32, u32at(12) as i32, u64::from_le_bytes(b[16..24].try_into().unwrap())))
    }
    #[cfg(not(all(target_arch = "x86_64", target_os = "macos")))]
    { Ok((r32(p) as i32, r32(p + 4) as i32, r32(p + 8) as i32, r32(p + 12) as i32, r64(p + 16))) }
}

/// A picture for AImageDecoder. The memory it lies in belongs to the app, or is a copy of a file.
struct Dec { d: &'static [u8], own: Option<Box<[u8]>>, i: image::Info, held: u8, /* what is wanted: size, part of it, format, colours not multiplied with alpha */ w: i32, h: i32, crop: Option<[i32; 4]>, fmt: i32, plain: bool }
#[cfg(all(target_arch = "x86_64", target_os = "macos"))]
static DEC_HANDLES: std::sync::OnceLock<std::sync::Mutex<std::collections::HashSet<usize>>> = std::sync::OnceLock::new();
fn dec_valid(p: u64) -> bool {
    #[cfg(all(target_arch = "x86_64", target_os = "macos"))]
    { p != 0 && DEC_HANDLES.get_or_init(Default::default).lock().unwrap().contains(&(p as usize)) }
    #[cfg(not(all(target_arch = "x86_64", target_os = "macos")))]
    { p != 0 }
}
fn dec(p: u64) -> Result<&'static mut Dec, Trap> {
    if !dec_valid(p) { return Err(Trap::New("Ljava/lang/IllegalArgumentException;", "Invalid AImageDecoder handle".into())); }
    Ok(unsafe { &mut *(p as usize as *mut Dec) })
}
fn decoder(d: &'static [u8], own: Option<Box<[u8]>>, out: u64) -> NRes {
    if out == 0 { return no(5); }
    let Some(mut i) = image::info(d) else { return no(9) };
    let held = image::held(d);
    if held >= 5 { std::mem::swap(&mut i.w, &mut i.h); }
    let (w, h) = (i.w, i.h);
    let h = crate::handle(Dec { d, own, i, held, w, h, crop: None, fmt: RGBA, plain: false });
    #[cfg(all(target_arch = "x86_64", target_os = "macos"))]
    DEC_HANDLES.get_or_init(Default::default).lock().unwrap().insert(h as usize);
    if let Err(e) = put64(out, h) {
        #[cfg(all(target_arch = "x86_64", target_os = "macos"))]
        DEC_HANDLES.get_or_init(Default::default).lock().unwrap().remove(&(h as usize));
        unsafe { drop(Box::from_raw(h as usize as *mut Dec)); }
        return Err(e);
    }
    Ok(0)
}
fn wide(d: &Dec) -> (i32, i32) { d.crop.map_or((d.w, d.h), |c| (c[2] - c[0], c[3] - c[1])) }
fn bytes(fmt: i32) -> i32 { match fmt { 4 | 7 => 2, 8 => 1, _ => 4 } }

pub fn functions(r: &mut dyn Table) {
    macro_rules! x { ($c:ident, $i:expr) => { $c.cpu.x[$i] } }
    // ---- AHardwareBuffer ----
    r.f("AHardwareBuffer_allocate", |_, c| { let (w, h, l, f, u) = desc(x!(c, 0))?; match Hard::new(w, h, l, f, u) { Some(b) => { let h = raw_hard(b); if let Err(e) = put64(x!(c, 1), h) { let _ = release_hard(h); return Err(e); } Ok(0) } None => { put64(x!(c, 1), 0)?; no(22) } } });
    r.f("AHardwareBuffer_isSupported", |_, c| { let (w, h, l, f, _) = desc(x!(c, 0))?; Ok(Hard::can(w, h, l, f) as u64) });
    r.f("AHardwareBuffer_acquire", |_, c| { if x!(c, 0) != 0 { acquire_hard(x!(c, 0))?; } Ok(0) });
    r.f("AHardwareBuffer_release", |_, c| { release_hard(x!(c, 0))?; Ok(0) });
    r.f("AHardwareBuffer_describe", |_, c| {
        let (b, p) = (at(x!(c, 0))?, x!(c, 1));
        for (i, v) in [b.b.w, b.b.h, 1, b.fmt].into_iter().enumerate() { put(p + i as u64 * 4, v as u32)?; }
        put64(p + 16, b.usage)?; put(p + 24, b.b.w as u32)?; put(p + 28, 0)?; put64(p + 32, 0)?;
        Ok(0)
    });
    // buffer, usage, fence, the part that matters, address; the longer one also says how many bytes a pixel and a line have
    r.f("AHardwareBuffer_lock", |_, c| { put64(x!(c, 4), at(x!(c, 0))?.bits().0 as u64)?; Ok(0) });
    r.f("AHardwareBuffer_lockAndGetInfo", |_, c| { let (p, bpp, row) = at(x!(c, 0))?.bits(); put64(x!(c, 4), p as u64)?; put(x!(c, 5), bpp as u32)?; put(x!(c, 6), row as u32)?; Ok(0) });
    r.f("AHardwareBuffer_lockPlanes", |_, c| {
        let (b, o) = (at(x!(c, 0))?, x!(c, 4));
        let l: Vec<(u64, usize, usize)> = match &b.b.yuv {
            Some(f) if b.fmt == YUV => (0..3).map(|k| { let s = (k > 0) as usize; let (a, st) = f.plane(k); (unsafe { f.px.as_ptr().add(a + (f.crop[1] >> s) * st + (f.crop[0] >> s)) } as u64, 1, st) }).collect(),
            _ => { let (p, bpp, row) = b.bits(); vec![(p as u64, bpp, row)] }
        };
        put(o, l.len() as u32)?;
        for (i, p) in l.iter().enumerate() { let q = o + 8 + i as u64 * 16; put64(q, p.0)?; put(q + 8, p.1 as u32)?; put(q + 12, p.2 as u32)?; }
        Ok(0)
    });
    // whoever holds a picture that was written has to see that
    r.f("AHardwareBuffer_unlock", |_, c| { at(x!(c, 0))?.b.dirty(); put(x!(c, 1), u32::MAX)?; Ok(0) });
    for n in ["AHardwareBuffer_sendHandleToUnixSocket", "AHardwareBuffer_recvHandleFromUnixSocket"] { r.f(n, |_, _| no(38)); }
    r.f("AHardwareBuffer_fromHardwareBuffer", |vm, c| { let o = deref(vm, c, x!(c, 1)); Ok(hard(vm, o).map_or(0, |h| Rc::as_ptr(h) as u64)) });
    r.f("ANativeWindow_toSurface", |vm, c| { let Some(surface) = super::ndk::window_surface(x!(c, 1)) else { return Ok(0); }; let k = ready(vm, "Landroid/view/Surface;")?; let h = crate::handle(surface); make(vm, k, "(J)V", &[h as u32, (h >> 32) as u32]) });
    r.f("AHardwareBuffer_toHardwareBuffer", |vm, c| { if x!(c, 1) == 0 { return Ok(0); } let k = ready(vm, "Landroid/hardware/HardwareBuffer;")?; let h = crate::handle(held(x!(c, 1))?); make(vm, k, "(J)V", &[h as u32, (h >> 32) as u32]) });
    r.f("AndroidBitmap_getHardwareBuffer", |vm, c| { let o = deref(vm, c, x!(c, 1)); if o == 0 { return no(1); } let h = vm.get_field(o, "mNativePtr") as i64; if !crate::fw::graphics::bmp(h).hard.get() { return no(1); } crate::fw::graphics::fat(h); let b = crate::fw::graphics::bmp(h).clone(); let h = raw_hard(Hard::of(b, 0)); if let Err(e) = put64(x!(c, 2), h) { let _ = release_hard(h); return Err(e); } Ok(0) });

    // ---- ASharedMemory ----
    r.f("ASharedMemory_create", |vm, c| { let n = x!(c, 1); if n == 0 { return no(22); } match shared(vm, n) { Ok(fd) => Ok(fd as u64), Err(e) => no(e) } });
    r.f("ASharedMemory_getSize", |vm, c| Ok(shared_size(vm, x!(c, 0) as i32).unwrap_or(0)));
    r.f("ASharedMemory_setProt", |vm, c| if shared_prot(vm, x!(c, 0) as i32, x!(c, 1) as i32) { Ok(0) } else { no(22) });
    r.f("ASharedMemory_dupFromJava", |vm, c| { let o = deref(vm, c, x!(c, 1)); if o == 0 { return no(1); } let f = vm.get_field(o, "mFileDescriptor") as crate::heap::Ref; let fd = fd_int(vm, f); match vm.ext.files.get(fd) { Ok(f) => Ok(vm.ext.files.add_fd(f) as u64), Err(e) => no(e) } });

    // ---- ASurfaceTexture ----
    r.f("ASurfaceTexture_fromSurfaceTexture", |vm, c| { let o = deref(vm, c, x!(c, 1)); let h = if o == 0 { 0 } else { vm.get_field(o, "mSurfaceTexture") }; Ok(if h == 0 { 0 } else { crate::fw::view::surface_texture_clone(h as i64).map_or(0, crate::fw::view::surface_texture_handle) }) });
    r.f("ASurfaceTexture_release", |_, c| { let _ = crate::fw::view::surface_texture_release(x!(c, 0) as i64); Ok(0) });
    r.f("ASurfaceTexture_acquireANativeWindow", |_, c| { let s = crate::fw::view::surface_texture_clone(x!(c, 0) as i64).ok_or_else(|| Trap::New("Ljava/lang/IllegalArgumentException;", "Invalid ASurfaceTexture handle".into()))?; Ok(super::ndk::window_on(s)) });
    r.f("ASurfaceTexture_attachToGLContext", |vm, c| { let s = crate::fw::view::surface_texture_clone(x!(c, 0) as i64).ok_or_else(|| Trap::New("Ljava/lang/IllegalArgumentException;", "Invalid ASurfaceTexture handle".into()))?; let id = s.borrow().id; crate::fw::gl::egl(vm).tex.insert(id, x!(c, 1) as u32); Ok(0) });
    r.f("ASurfaceTexture_detachFromGLContext", |vm, c| { let s = crate::fw::view::surface_texture_clone(x!(c, 0) as i64).ok_or_else(|| Trap::New("Ljava/lang/IllegalArgumentException;", "Invalid ASurfaceTexture handle".into()))?; let id = s.borrow().id; crate::fw::gl::egl(vm).tex.remove(&id); Ok(0) });
    r.f("ASurfaceTexture_updateTexImage", |vm, c| { let s = crate::fw::view::surface_texture_clone(x!(c, 0) as i64).ok_or_else(|| Trap::New("Ljava/lang/IllegalArgumentException;", "Invalid ASurfaceTexture handle".into()))?; crate::fw::gl::update_tex(vm, &s); Ok(0) });
    r.f("ASurfaceTexture_getTransformMatrix", |_, c| { let s = crate::fw::view::surface_texture_clone(x!(c, 0) as i64).ok_or_else(|| Trap::New("Ljava/lang/IllegalArgumentException;", "Invalid ASurfaceTexture handle".into()))?; for (i, v) in crate::fw::view::matrix(&s.borrow()).iter().enumerate() { put(x!(c, 1) + i as u64 * 4, v.to_bits())?; } Ok(0) });
    r.f("ASurfaceTexture_getTimestamp", |vm, c| { let s = crate::fw::view::surface_texture_clone(x!(c, 0) as i64).ok_or_else(|| Trap::New("Ljava/lang/IllegalArgumentException;", "Invalid ASurfaceTexture handle".into()))?; let id = s.borrow().id; Ok(crate::fw::gl::egl(vm).shot.get(&id).map_or(0, |s| s.1)) });

    // ---- AImageDecoder: -2 something is wrong in the middle, -3 not in that format, -4 not in that size, -5 not like that, -7 the file, -9 it is no picture ----
    r.f("AImageDecoder_createFromBuffer", |_, c| {
        let (p, n, out) = (x!(c, 0), x!(c, 1), x!(c, 2));
        if p == 0 || out == 0 || n == 0 || n > 64 * 1024 * 1024 { return no(5); }
        #[cfg(all(target_arch = "x86_64", target_os = "macos"))]
        { let Some(v) = super::jni::read_native_buffer(p, n as usize) else { return no(5) }; whole(v, out) }
        #[cfg(not(all(target_arch = "x86_64", target_os = "macos")))]
        { decoder(unsafe { std::slice::from_raw_parts(p as usize as *const u8, n as usize) }, None, out) }
    });
    fn whole(v: Vec<u8>, out: u64) -> NRes { let b = v.into_boxed_slice(); let d = unsafe { std::slice::from_raw_parts(b.as_ptr(), b.len()) }; decoder(d, Some(b), out) }
    r.f("AImageDecoder_createFromFd", |vm, c| {
        let fd = x!(c, 0) as i32;
        let n = vm.ext.files.fstat(fd).map_or(0, |s| s.size);
        let p = vm.ext.files.seek(fd, 0, 1).unwrap_or(0);
        let all = (n - p.min(n)) as usize;
        let mut v = vec![0; all.min(64)];
        if !v.is_empty() && vm.ext.files.read(fd, &mut v, Some(p), &mut |_| {}).is_ok() && !image::maybe(&v) { return no(9); }
        v.resize(all, 0);
        if v.is_empty() || vm.ext.files.read(fd, &mut v, Some(p), &mut |_| {}).is_err() { return no(7); }
        whole(v, x!(c, 1))
    });
    r.f("AImageDecoder_createFromAAsset", |_, c| {
        #[cfg(all(target_arch = "x86_64", target_os = "macos"))]
        { let v = super::ndk::read_asset_bytes(x!(c, 0))?; whole(v, x!(c, 1)) }
        #[cfg(not(all(target_arch = "x86_64", target_os = "macos")))]
        { let a = unsafe { &mut *(x!(c, 0) as usize as *mut crate::fw::assets::Asset) }; a.pos = 0; let mut v = vec![0; a.size as usize]; a.read(&mut v); whole(v, x!(c, 1)) }
    });
    r.f("AImageDecoder_delete", |_, c| { let h = x!(c, 0); if h != 0 { let _ = dec(h)?; #[cfg(all(target_arch = "x86_64", target_os = "macos"))] DEC_HANDLES.get_or_init(Default::default).lock().unwrap().remove(&(h as usize)); unsafe { drop(Box::from_raw(h as usize as *mut Dec)); } } Ok(0) });
    r.f("AImageDecoder_getHeaderInfo", |_, c| Ok(x!(c, 0)));
    r.f("AImageDecoderHeaderInfo_getWidth", |_, c| Ok(dec(x!(c, 0))?.i.w as u64));
    r.f("AImageDecoderHeaderInfo_getHeight", |_, c| Ok(dec(x!(c, 0))?.i.h as u64));
    r.f("AImageDecoderHeaderInfo_getMimeType", |_, c| Ok(match dec(x!(c, 0))?.i.mime { "image/png" => c"image/png", "image/jpeg" => c"image/jpeg", "image/webp" => c"image/webp", _ => c"image/gif" }.as_ptr() as u64));
    r.f("AImageDecoderHeaderInfo_getAndroidBitmapFormat", |_, _| Ok(1));
    // premultiplied 0, solid 1; sRGB
    r.f("AImageDecoderHeaderInfo_getAlphaFlags", |_, c| Ok(!dec(x!(c, 0))?.i.alpha as u64));
    r.f("AImageDecoderHeaderInfo_getDataSpace", |_, _| Ok(142671872));
    r.f("AImageDecoder_setDataSpace", |_, _| Ok(0));
    r.f("AImageDecoder_setAndroidBitmapFormat", |_, c| { let f = x!(c, 1) as i32; if !matches!(f, 1 | 4) { return no(3); } dec(x!(c, 0))?.fmt = f; Ok(0) });
    r.f("AImageDecoder_setUnpremultipliedRequired", |_, c| { dec(x!(c, 0))?.plain = x!(c, 1) as u8 != 0; Ok(0) });
    r.f("AImageDecoder_setTargetSize", |_, c| { let (w, h) = (x!(c, 1) as i32, x!(c, 2) as i32); if !image::fits(w, h) { return no(4); } let d = dec(x!(c, 0))?; (d.w, d.h, d.crop) = (w, h, None); Ok(0) });
    r.f("AImageDecoder_computeSampledSize", |_, c| { let (d, s) = (dec(x!(c, 0))?, x!(c, 1) as i32); if s < 1 { return no(5); } put(x!(c, 2), (d.i.w / s).max(1) as u32)?; put(x!(c, 3), (d.i.h / s).max(1) as u32)?; Ok(0) });
    // the rectangle comes by value, in two registers
    r.f("AImageDecoder_setCrop", |_, c| {
        let d = dec(x!(c, 0))?;
        let v = [x!(c, 1) as i32, (x!(c, 1) >> 32) as i32, x!(c, 2) as i32, (x!(c, 2) >> 32) as i32];
        if v == [0; 4] { d.crop = None; return Ok(0); }
        if v[0] < 0 || v[1] < 0 || v[2] <= v[0] || v[3] <= v[1] || v[2] > d.w || v[3] > d.h { return no(5); }
        d.crop = Some(v);
        Ok(0)
    });
    r.f("AImageDecoder_getMinimumStride", |_, c| { let d = dec(x!(c, 0))?; Ok((wide(d).0 * bytes(d.fmt)) as u64) });
    r.f("AImageDecoder_decodeImage", |_, c| {
        // decoder, pixels, bytes from line to line, how much room there is
        let (d, p, row, room) = (dec(x!(c, 0))?, x!(c, 1), x!(c, 2) as usize, x!(c, 3) as usize);
        let ((w, h), n) = (wide(d), bytes(d.fmt) as usize);
        if p == 0 || row < w as usize * n || room < row * (h as usize - 1) + w as usize * n { return no(5); }
        let s = (d.i.w / d.w.max(1)).min(d.i.h / d.h.max(1)).max(1);
        let Some(b) = image::decode(d.d, s) else { return no(2) };
        let b = image::upright(b, d.held);
        let b = if (b.w, b.h) != (d.w, d.h) { crate::fw::graphics::resize(Rc::new(b), d.w, d.h) } else { b };
        let from = d.crop.unwrap_or([0; 4]);
        let mut l = vec![0u32; b.w as usize];
        for y in 0..h {
            b.line(y + from[1], &mut l);
            #[cfg(all(target_arch = "x86_64", target_os = "macos"))]
            let mut row_bytes = vec![0u8; w as usize * n];
            #[cfg(all(target_arch = "x86_64", target_os = "macos"))]
            let o = row_bytes.as_mut_slice();
            #[cfg(not(all(target_arch = "x86_64", target_os = "macos")))]
            let o = unsafe { std::slice::from_raw_parts_mut((p as usize + y as usize * row) as *mut u8, w as usize * n) };
            for (o, v) in o.chunks_exact_mut(n).zip(&l[from[0] as usize..]) {
                if n == 2 { o.copy_from_slice(&(to565(*v) as u16).to_le_bytes()); continue; }
                let a = v >> 24;
                let v = if d.plain && a != 0 && a != 255 { let f = |s: u32| (((v >> s & 255) * 255 + a / 2) / a).min(255) << s; a << 24 | f(16) | f(8) | f(0) } else { *v };
                o.copy_from_slice(&v.to_le_bytes());
            }
            #[cfg(all(target_arch = "x86_64", target_os = "macos"))]
            if !super::jni::write_native_buffer(p + (y as u64 * row as u64), &row_bytes) { return no(5); }
        }
        Ok(0)
    });
    // info, dataspace, pixels, 0 JPEG 1 PNG 3 WebP lossy 4 lossless, quality, something for the function, bool fn(it, bytes, how many)
    r.f("AndroidBitmap_compress", |vm, c| {
        let (i, p, kind, q, f) = (x!(c, 0), x!(c, 2), x!(c, 3) as i32, x!(c, 4) as i32, x!(c, 6));
        if i == 0 || p == 0 || f == 0 { return no(1); }
        #[cfg(all(target_arch = "x86_64", target_os = "macos"))]
        let Some(info) = super::jni::read_native_buffer(i, 20) else { return no(1) };
        #[cfg(all(target_arch = "x86_64", target_os = "macos"))]
        let info32 = |o: usize| u32::from_le_bytes(info[o..o + 4].try_into().unwrap());
        #[cfg(all(target_arch = "x86_64", target_os = "macos"))]
        let (w, h, row, fmt, alpha) = (info32(0) as usize, info32(4) as usize, info32(8) as usize, info32(12), info32(16) & 3);
        #[cfg(not(all(target_arch = "x86_64", target_os = "macos")))]
        let (w, h, row, fmt, alpha) = (r32(i) as usize, r32(i + 4) as usize, r32(i + 8) as usize, r32(i + 12), r32(i + 16) & 3);
        if !matches!(fmt, 1 | 4) || w == 0 || h == 0 || w > 16384 || h > 16384 { return no(1); }
        let n = if fmt == 4 { 2 } else { 4 };
        let Some(min_row) = w.checked_mul(n) else { return no(1) };
        if row < min_row { return no(1); }
        let Some(pixels_len) = row.checked_mul(h - 1).and_then(|n| n.checked_add(min_row)) else { return no(1) };
        #[cfg(all(target_arch = "x86_64", target_os = "macos"))]
        if pixels_len > 64 * 1024 * 1024 { return no(1); }
        #[cfg(all(target_arch = "x86_64", target_os = "macos"))]
        let Some(pixels) = super::jni::read_native_buffer(p, pixels_len) else { return no(1) };
        let get = |x: usize, y: usize| {
            #[cfg(all(target_arch = "x86_64", target_os = "macos"))]
            let v = if fmt == 4 { let o = y * row + x * 2; from565(u16::from_le_bytes([pixels[o], pixels[o + 1]]) as u32) } else { let o = y * row + x * 4; u32::from_le_bytes(pixels[o..o + 4].try_into().unwrap()) };
            #[cfg(not(all(target_arch = "x86_64", target_os = "macos")))]
            let v = if fmt == 4 { from565((r32(p + (y * row + x * 2) as u64 & !3) >> (((p as usize + y * row + x * 2) & 2) * 8)) & 0xffff) } else { r32(p + (y * row + x * 4) as u64) };
            if fmt == 4 { return v; }
            if alpha != 2 { return v; }
            let a = v >> 24;
            let m = |s: u32| ((v >> s & 255) * a + 127) / 255 << s;
            a << 24 | m(16) | m(8) | m(0)
        };
        let solid = alpha == 1 || fmt == 4;
        let v = match kind { 0 => crate::gfx::jpeg::encode(w, h, q.clamp(0, 100), &get), 1 => image::encode_png(w, h, solid, &get), 3 | 4 => image::encode_webp(w, h, solid, &get).unwrap_or_default(), _ => return no(1) };
        if v.is_empty() { return no(1); }
        // the function gets all of it at once, and returns to the one after this
        let b = Box::leak(v.into_boxed_slice());
        c.cpu.sp -= 32;
        for (k, v) in [c.cpu.x[30], b.as_ptr() as u64, b.len() as u64].into_iter().enumerate() {
            if let Err(e) = put64(c.cpu.sp + k as u64 * 8, v) {
                unsafe { drop(Box::from_raw(std::ptr::slice_from_raw_parts_mut(b.as_mut_ptr(), b.len()))); }
                c.cpu.sp += 32;
                return Err(e);
            }
        }
        c.cpu.x[1] = b.as_ptr() as u64;
        c.cpu.x[2] = b.len() as u64;
        c.cpu.x[30] = f;
        c.tail = vm.proc().stubs + id("<picture given>").unwrap() as u64 * 8;
        Ok(x!(c, 5))
    });
    r.f("<picture given>", |_, c| {
        let sp = c.cpu.sp;
        let (p, n) = (r64(sp + 8), r64(sp + 16));
        if p != 0 && n != 0 && n <= isize::MAX as u64 { unsafe { drop(Box::from_raw(std::ptr::slice_from_raw_parts_mut(p as usize as *mut u8, n as usize))); } }
        c.cpu.x[30] = r64(sp);
        c.cpu.sp += 32;
        if x!(c, 0) as u8 != 0 { Ok(0) } else { no(1) }
    });

    // ---- Vulkan: the loader is there as on every phone, but no driver behind it, and that has to be said ----
    for n in ["vkCreateInstance", "vkEnumeratePhysicalDevices", "vkCreateDevice"] { r.f(n, |_, _| Ok(-9i32 as u32 as u64)); }
    r.f("vkEnumerateInstanceVersion", |_, c| { put(x!(c, 0), 1 << 22 | 1 << 12); Ok(0) });
    r.f("vkEnumerateInstanceExtensionProperties", |_, c| { put(x!(c, 1), 0); Ok(0) });
    r.f("vkEnumerateInstanceLayerProperties", |_, c| { put(x!(c, 0), 0); Ok(0) });
    // before there is an instance only what makes one has an address, and there never is one
    r.f("vkGetInstanceProcAddr", |vm, c| {
        let n = unsafe { cstr(x!(c, 1)) };
        Ok(if x!(c, 0) == 0 && (n == "vkCreateInstance" || n.starts_with("vkEnumerateInstance")) { super::gl::address(vm, &n) } else { 0 })
    });
    r.f("vkGetDeviceProcAddr", |_, _| Ok(0));
    // questions about names by way of the system: apps have other ways
    for n in ["android_res_nquery", "android_res_nsend"] { r.f(n, |_, _| no(38)); }
}
