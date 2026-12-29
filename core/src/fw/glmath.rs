// Some texts follow Android (Apache-2.0), see NOTICE
//! Natives of android.opengl that need no context: products of matrices, what is inside of the picture, and files with ETC1.
use crate::gl::etc;
use crate::heap::Ref;
use crate::natives::lang::err;
use crate::vm::*;

/// `n` numbers of an array from an offset on, or the exception that the framework has for it
fn at<T>(vm: &Vm, r: Ref, off: i32, n: usize) -> Result<&'static mut [T], Trap> {
    if r == 0 { return err("Ljava/lang/IllegalArgumentException;", "array == null"); }
    let len = vm.heap.len(r) as usize;
    if off < 0 || off as usize + n > len { return err("Ljava/lang/IllegalArgumentException;", "length - offset < n"); }
    Ok(unsafe { std::slice::from_raw_parts_mut((vm.heap.ptr(r).add(8) as *mut T).add(off as usize), n) })
}
pub fn mul(a: &[f32], b: &[f32]) -> [f32; 16] {
    let mut r = [0f32; 16];
    for i in 0..4 { let c = &b[i * 4..]; for j in 0..4 { r[i * 4 + j] = a[j] * c[0] + a[4 + j] * c[1] + a[8 + j] * c[2] + a[12 + j] * c[3]; } }
    r
}
/// The six planes of a projection, looking inwards, with length one
fn planes(m: &[f32]) -> [[f32; 4]; 6] {
    let row = |k: usize| [m[k], m[4 + k], m[8 + k], m[12 + k]];
    let w = row(3);
    std::array::from_fn(|i| {
        let r = row(i / 2);
        let s = if i & 1 == 0 { 1.0 } else { -1.0 };
        let p: [f32; 4] = std::array::from_fn(|k| w[k] + s * r[k]);
        let l = (p[0] * p[0] + p[1] * p[1] + p[2] * p[2]).sqrt();
        p.map(|v| v / l)
    })
}
fn dist(p: &[f32; 4], v: &[f32]) -> f32 { p[0] * v[0] + p[1] * v[1] + p[2] * v[2] + p[3] }

// ---- ETC1 ----
const HEAD: usize = 16;
fn size(w: u32, h: u32) -> u32 { (w + 3 & !3) * (h + 3 & !3) >> 1 }
fn be(p: *const u8, o: usize) -> u32 { unsafe { (*p.add(o) as u32) << 8 | *p.add(o + 1) as u32 } }
/// A block out of sixteen pixels (RGB, rows of four), of which `mask` tells the ones that count
fn encode(px: &[[i32; 3]; 16], mask: u32) -> [u8; 8] {
    const MOD: [[i32; 2]; 8] = [[2, 8], [5, 17], [9, 29], [13, 42], [18, 60], [24, 80], [33, 106], [47, 183]];
    let mut best = (i64::MAX, [0u8; 8]);
    for flip in 0..2 {
        let half = |i: usize| if flip == 1 { i / 8 } else { i % 4 / 2 };
        let mut mean = [[0i32; 3]; 2];
        for (h, m) in mean.iter_mut().enumerate() {
            let (mut n, mut s) = (0, [0i32; 3]);
            for i in (0..16).filter(|i| half(*i) == h && mask >> i & 1 != 0) { n += 1; for k in 0..3 { s[k] += px[i][k]; } }
            if n > 0 { *m = s.map(|v| (v + n / 2) / n); }
        }
        // five bits and a small difference if it is small enough, four bits otherwise
        let five = mean.map(|m| m.map(|v| (v * 31 + 127) / 255));
        let diff = (0..3).all(|k| (-4..4).contains(&(five[1][k] - five[0][k])));
        let four = mean.map(|m| m.map(|v| (v * 15 + 127) / 255));
        let base = if diff { five.map(|m| m.map(|v| v << 3 | v >> 2)) } else { four.map(|m| m.map(|v| v * 17)) };
        let (mut err, mut tab, mut bits) = (0i64, [0usize; 2], 0u32);
        for h in 0..2 {
            let mut b = (i64::MAX, 0, 0u32);
            for (t, d) in MOD.iter().enumerate() {
                let (mut e, mut w) = (0i64, 0u32);
                for i in (0..16).filter(|i| half(*i) == h) {
                    let (mut m, mut c) = (i64::MAX, 0);
                    for (k, v) in [d[0], d[1], -d[0], -d[1]].iter().enumerate() {
                        let x: i64 = (0..3).map(|q| { let z = ((base[h][q] + v).clamp(0, 255) - px[i][q]) as i64; z * z }).sum();
                        if x < m { m = x; c = k as u32; }
                    }
                    if mask >> i & 1 != 0 { e += m; }
                    let k = (i % 4) * 4 + i / 4;
                    w |= (c >> 1) << (16 + k) | (c & 1) << k;
                }
                if e < b.0 { b = (e, t, w); }
            }
            err += b.0; tab[h] = b.1; bits |= b.2;
        }
        if err < best.0 {
            let mut hi = (tab[0] as u32) << 5 | (tab[1] as u32) << 2 | (diff as u32) << 1 | flip as u32;
            for k in 0..3 {
                let s = 24 - k as u32 * 8;
                hi |= if diff { (five[0][k] as u32) << (s + 3) | ((five[1][k] - five[0][k]) as u32 & 7) << s } else { (four[0][k] as u32) << (s + 4) | (four[1][k] as u32) << s };
            }
            let mut o = [0u8; 8];
            o[..4].copy_from_slice(&hi.to_be_bytes()); o[4..].copy_from_slice(&bits.to_be_bytes());
            best = (err, o);
        }
    }
    best.1
}

pub fn register(n: &mut Nats) {
    n.class("Landroid/opengl/Matrix;");
    n.n("multiplyMM", |vm, a| { let r = at::<f32>(vm, a.r(0), a.i(1), 16)?; let v = mul(at(vm, a.r(2), a.i(3), 16)?, at(vm, a.r(4), a.i(5), 16)?); r.copy_from_slice(&v); Ok(0) });
    n.n("multiplyMV", |vm, a| {
        let r = at::<f32>(vm, a.r(0), a.i(1), 4)?;
        let (m, v) = (at::<f32>(vm, a.r(2), a.i(3), 16)?, at::<f32>(vm, a.r(4), a.i(5), 4)?);
        let x: [f32; 4] = std::array::from_fn(|j| m[j] * v[0] + m[4 + j] * v[1] + m[8 + j] * v[2] + m[12 + j] * v[3]);
        r.copy_from_slice(&x);
        Ok(0)
    });
    n.class("Landroid/opengl/Visibility;");
    n.n("computeBoundingSphere", |vm, a| {
        let c = a.i(2).max(0) as usize;
        let (p, s) = (at::<f32>(vm, a.r(0), a.i(1), c * 3)?, at::<f32>(vm, a.r(3), a.i(4), 4)?);
        if c == 0 { return err("Ljava/lang/IllegalArgumentException;", "positionsCount < 1"); }
        for k in 0..3 { let (mut lo, mut hi) = (f32::MAX, f32::MIN); for v in p.chunks(3) { lo = lo.min(v[k]); hi = hi.max(v[k]); } s[k] = (lo + hi) * 0.5; }
        s[3] = p.chunks(3).map(|v| (0..3).map(|k| (v[k] - s[k]) * (v[k] - s[k])).sum::<f32>()).fold(0.0, f32::max).sqrt();
        Ok(0)
    });
    n.n("frustumCullSpheres", |vm, a| {
        let c = a.i(4).max(0) as usize;
        let f = planes(at(vm, a.r(0), a.i(1), 16)?);
        let (s, cap) = (at::<f32>(vm, a.r(2), a.i(3), c * 4)?, a.i(7).max(0) as usize);
        let out = at::<i32>(vm, a.r(5), a.i(6), cap)?;
        let mut n = 0;
        for (i, v) in s.chunks(4).enumerate() { if f.iter().all(|p| dist(p, v) > -v[3]) { if n < cap { out[n] = i as i32; } n += 1; } }
        Ok(n as u64)
    });
    n.n("visibilityTest", |vm, a| {
        let c = a.i(6).max(0) as usize;
        let f = planes(at(vm, a.r(0), a.i(1), 16)?);
        let ix = at::<u16>(vm, a.r(4), a.i(5), c)?;
        let p = at::<f32>(vm, a.r(2), a.i(3), ix.iter().map(|i| *i as usize * 3 + 3).max().unwrap_or(0))?;
        // 0: no triangle can be seen, 2: all of them are inside, 1: something between
        let (mut some, mut all) = (false, true);
        for t in ix.chunks_exact(3) {
            let v = |k: usize| &p[t[k] as usize * 3..];
            if f.iter().any(|q| (0..3).all(|k| dist(q, v(k)) < 0.0)) { all = false; continue; }
            some = true;
            if f.iter().any(|q| (0..3).any(|k| dist(q, v(k)) < 0.0)) { all = false; }
        }
        Ok(if !some { 0 } else if all { 2 } else { 1 })
    });
    n.class("Landroid/opengl/ETC1;");
    fn need(vm: &Vm, r: Ref, n: usize) -> NRes {
        if r == 0 { return err("Ljava/lang/IllegalArgumentException;", "buffer == null"); }
        let (Some(limit), Some(pos)) = (i64::try_from(vm.get_field(r, "limit")).ok(), i64::try_from(vm.get_field(r, "position")).ok()) else { return err("Ljava/lang/IllegalArgumentException;", "Invalid ByteBuffer range"); };
        let shift = vm.get_field(r, "_elementSizeShift");
        if limit < pos || shift > 3 { return err("Ljava/lang/IllegalArgumentException;", "Invalid ByteBuffer range"); }
        let Some(left) = usize::try_from(limit - pos).ok().and_then(|n| n.checked_mul(1usize << shift)) else { return err("Ljava/lang/IllegalArgumentException;", "Invalid ByteBuffer range"); };
        if left < n { return err("Ljava/lang/IllegalArgumentException;", "out's remaining data < needed"); }
        Ok(super::buf_at(vm, r) as usize as u64)
    }
    fn input(vm: &Vm, r: Ref, n: usize) -> Result<Vec<u8>, Trap> {
        let p = need(vm, r, n)?;
        super::read_guest_buffer(p, n).ok_or_else(|| Trap::New("Ljava/lang/IllegalArgumentException;", "Unreadable ETC1 ByteBuffer".into()))
    }
    fn output(vm: &Vm, r: Ref, b: &[u8]) -> NRes {
        let p = need(vm, r, b.len())?;
        if !super::write_guest_buffer(p, b) { return err("Ljava/lang/IllegalArgumentException;", "Unwritable ETC1 ByteBuffer"); }
        Ok(0)
    }
    fn blank(n: usize) -> Result<Vec<u8>, Trap> {
        let mut b = Vec::new();
        if b.try_reserve_exact(n).is_err() { return err("Ljava/lang/OutOfMemoryError;", "ETC1 buffer staging"); }
        b.resize(n, 0);
        Ok(b)
    }
    fn encoded_len(w: usize, h: usize) -> Option<usize> { w.div_ceil(4).checked_mul(h.div_ceil(4))?.checked_mul(8) }
    n.n("getEncodedDataSize", |_, a| Ok(size(a.u(0), a.u(1)) as u64));
    n.n("formatHeader", |vm, a| {
        let (w, h) = (a.u(1), a.u(2));
        let (Some(ew), Some(eh)) = (w.checked_add(3).map(|x| x & !3), h.checked_add(3).map(|x| x & !3)) else { return err("Ljava/lang/IllegalArgumentException;", "Invalid ETC1 dimensions"); };
        let mut b = *b"PKM 10\0\0\0\0\0\0\0\0\0\0";
        for (o, v) in [(8, ew), (10, eh), (12, w), (14, h)] { b[o..o + 2].copy_from_slice(&(v as u16).to_be_bytes()); }
        output(vm, a.r(0), &b)
    });
    n.n("isValid", |vm, a| {
        let b = input(vm, a.r(0), HEAD)?;
        let be = |o| (b[o] as u32) << 8 | b[o + 1] as u32;
        let ok = &b[..6] == b"PKM 10" && be(6) == 0;
        let (ew, eh, w, h) = (be(8), be(10), be(12), be(14));
        Ok((ok && ew >= w && ew - w < 4 && eh >= h && eh - h < 4) as u64)
    });
    n.n("getWidth", |vm, a| { let b = input(vm, a.r(0), HEAD)?; Ok(((b[12] as u32) << 8 | b[13] as u32) as u64) });
    n.n("getHeight", |vm, a| { let b = input(vm, a.r(0), HEAD)?; Ok(((b[14] as u32) << 8 | b[15] as u32) as u64) });
    n.n("decodeBlock", |vm, a| {
        let i = input(vm, a.r(0), 8)?;
        let mut px = [0u32; 16];
        etc::colour(&i, false, &mut px);
        let mut o = blank(48)?;
        for (k, v) in px.iter().enumerate() { o[k * 3..k * 3 + 3].copy_from_slice(&v.to_le_bytes()[..3]); }
        output(vm, a.r(1), &o)
    });
    n.n("encodeBlock", |vm, a| {
        let i = input(vm, a.r(0), 48)?;
        let px = std::array::from_fn(|k| std::array::from_fn(|c| i[k * 3 + c] as i32));
        let b = encode(&px, a.u(1));
        output(vm, a.r(2), &b)
    });
    // in, out, width, height, bytes of a pixel, bytes of a row
    n.n("decodeImage", |vm, a| {
        let (w, h, size_px, stride) = (a.u(2) as usize, a.u(3) as usize, a.u(4) as usize, a.u(5) as usize);
        if !(2..=3).contains(&size_px) || w.checked_mul(size_px).is_none_or(|n| stride < n) { return err("Ljava/lang/IllegalArgumentException;", "pixelSize/stride"); }
        let (Some(encoded), Some(out_len)) = (encoded_len(w, h), stride.checked_mul(h)) else { return err("Ljava/lang/IllegalArgumentException;", "Invalid ETC1 dimensions"); };
        let i = input(vm, a.r(0), encoded)?;
        let mut o = blank(out_len)?;
        let row = w.div_ceil(4);
        for y in (0..h).step_by(4) { for x in (0..w).step_by(4) {
            let mut px = [0u32; 16];
            let at = (y / 4 * row + x / 4) * 8;
            etc::colour(&i[at..at + 8], false, &mut px);
            for v in 0..(h - y).min(4) { for u in 0..(w - x).min(4) {
                let p = px[v * 4 + u];
                let at = (y + v) * stride + (x + u) * size_px;
                if size_px == 3 { o[at..at + 3].copy_from_slice(&p.to_le_bytes()[..3]); }
                else { let s = (p >> 3 & 31) << 11 | (p >> 10 & 63) << 5 | p >> 19 & 31; o[at..at + 2].copy_from_slice(&(s as u16).to_le_bytes()); }
            } }
        } }
        output(vm, a.r(1), &o)
    });
    // in, width, height, bytes of a pixel, bytes of a row, out
    n.n("encodeImage", |vm, a| {
        let (w, h, size_px, stride) = (a.u(1) as usize, a.u(2) as usize, a.u(3) as usize, a.u(4) as usize);
        if !(2..=3).contains(&size_px) || w.checked_mul(size_px).is_none_or(|n| stride < n) { return err("Ljava/lang/IllegalArgumentException;", "pixelSize/stride"); }
        let (Some(in_len), Some(encoded)) = (stride.checked_mul(h), encoded_len(w, h)) else { return err("Ljava/lang/IllegalArgumentException;", "Invalid ETC1 dimensions"); };
        let i = input(vm, a.r(0), in_len)?;
        let mut o = blank(encoded)?;
        let row = w.div_ceil(4);
        for y in (0..h).step_by(4) { for x in (0..w).step_by(4) {
            let (mut px, mut mask) = ([[0i32; 3]; 16], 0);
            for v in 0..(h - y).min(4) { for u in 0..(w - x).min(4) {
                let at = (y + v) * stride + (x + u) * size_px;
                mask |= 1 << (v * 4 + u);
                px[v * 4 + u] = if size_px == 3 { std::array::from_fn(|c| i[at + c] as i32) } else { let s = u16::from_le_bytes([i[at], i[at + 1]]) as i32; let (r, g, b) = (s >> 11, s >> 5 & 63, s & 31); [r << 3 | r >> 2, g << 2 | g >> 4, b << 3 | b >> 2] };
            } }
            let b = encode(&px, mask);
            let at = (y / 4 * row + x / 4) * 8;
            o[at..at + 8].copy_from_slice(&b);
        } }
        output(vm, a.r(5), &o)
    });
}
#[cfg(test)]
mod tests {
    #[test]
    fn etc1_there_and_back() {
        // a slope that a block can hold well
        let px: [[i32; 3]; 16] = std::array::from_fn(|i| { let v = 90 + (i as i32 / 4) * 12; [v, v + 20, v + 40] });
        let b = super::encode(&px, 0xffff);
        let mut o = [0u32; 16];
        super::etc::colour(&b, false, &mut o);
        for i in 0..16 { for k in 0..3 { let v = (o[i] >> (8 * k) & 255) as i32; assert!((v - px[i][k]).abs() < 16, "{i} {k}: {v} {}", px[i][k]); } }
    }
}
