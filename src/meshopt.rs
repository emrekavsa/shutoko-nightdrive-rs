//! meshoptimizer çözücüsü (EXT_meshopt_compression): vertex (v0/v1), üçgen indeksi, indeks dizisi ve filtreler.
//! `node_modules/meshoptimizer/meshopt_decoder_reference.js` işlem sırasıyla çevrildi; gerçek varlıklarda
//! üretim (wasm) çözücüsüyle bayt bayt doğrulanır (`tests/meshopt.rs`).

#[derive(Debug)]
pub struct MeshoptError(pub &'static str);

type Res<T> = Result<T, MeshoptError>;

fn ensure(cond: bool, msg: &'static str) -> Res<()> {
    if cond { Ok(()) } else { Err(MeshoptError(msg)) }
}

fn dezig(v: u32) -> u32 {
    if v & 1 != 0 { !(v >> 1) } else { v >> 1 }
}

/// JS `Math.round`: yarımlar +sonsuza yuvarlanır.
fn js_round(x: f64) -> f64 {
    (x + 0.5).floor()
}

fn at(source: &[u8], i: usize) -> Res<u8> {
    source.get(i).copied().ok_or(MeshoptError("kaynak taştı"))
}

pub fn decode_vertex_buffer(element_count: usize, byte_stride: usize, source: &[u8], filter: &str) -> Res<Vec<u8>> {
    ensure(!source.is_empty() && (source[0] == 0xa0 || source[0] == 0xa1), "vertex başlığı geçersiz")?;
    ensure(byte_stride > 0 && byte_stride % 4 == 0, "stride 4'ün katı olmalı")?;
    let version = source[0] & 0x0f;
    let max_block = ((0x2000 / byte_stride) & !0x0f).min(0x100);
    ensure(max_block > 0, "stride çok büyük")?;
    let mut target = vec![0u8; element_count * byte_stride];
    let mut deltas = vec![0u8; max_block * byte_stride];
    let tail_size = if version == 0 { byte_stride } else { byte_stride + byte_stride / 4 };
    ensure(source.len() >= 1 + tail_size, "kuyruk eksik")?;
    let tail = source.len() - tail_size;
    let mut temp: Vec<u8> = source[tail..tail + byte_stride].to_vec();
    let channels: Vec<u8> = if version == 0 { Vec::new() } else { source[tail + byte_stride..tail + tail_size].to_vec() };
    let mut src = 1usize;
    const HEADER_MODES: [[u32; 4]; 3] = [[0, 2, 4, 8], [0, 1, 2, 4], [1, 2, 4, 8]];

    let mut base = 0usize;
    while base < element_count {
        let count = (element_count - base).min(max_block);
        let groups = ((count + 0x0f) & !0x0f) >> 4;
        let header_bytes = ((groups + 3) & !3) >> 2;
        let control = src;
        if version != 0 { src += byte_stride / 4; }
        deltas.iter_mut().for_each(|d| *d = 0);

        for byte in 0..byte_stride {
            let delta_base = byte * count;
            let control_mode = if version == 0 { 0 } else { (at(source, control + (byte >> 2))? >> ((byte & 3) << 1)) & 3 };
            if control_mode == 2 { continue; }
            if control_mode == 3 {
                ensure(src + count <= source.len(), "ham delta taştı")?;
                deltas[delta_base..delta_base + count].copy_from_slice(&source[src..src + count]);
                src += count;
                continue;
            }
            let header_bits = src;
            src += header_bytes;
            for group in 0..groups {
                let mode = ((at(source, header_bits + (group >> 2))? >> ((group & 3) << 1)) & 3) as usize;
                let mode_bits = HEADER_MODES[if version == 0 { 0 } else { control_mode as usize + 1 }][mode];
                let off = delta_base + (group << 4);
                match mode_bits {
                    0 => {}
                    1 => {
                        let b = src; src += 2;
                        for m in 0..16usize {
                            let mut d = (at(source, b + (m >> 3))? >> (m & 7)) & 1;
                            if d == 1 { d = at(source, src)?; src += 1; }
                            deltas[off + m] = d;
                        }
                    }
                    2 => {
                        let b = src; src += 4;
                        for m in 0..16usize {
                            let shift = 6 - ((m & 3) << 1);
                            let mut d = (at(source, b + (m >> 2))? >> shift) & 3;
                            if d == 3 { d = at(source, src)?; src += 1; }
                            deltas[off + m] = d;
                        }
                    }
                    4 => {
                        let b = src; src += 8;
                        for m in 0..16usize {
                            let shift = 4 - ((m & 1) << 2);
                            let mut d = (at(source, b + (m >> 1))? >> shift) & 0x0f;
                            if d == 0x0f { d = at(source, src)?; src += 1; }
                            deltas[off + m] = d;
                        }
                    }
                    _ => {
                        ensure(src + 16 <= source.len(), "ham grup taştı")?;
                        // JS TypedArray.set: hedefin sonunu aşan kısım sessizce kesilmez, burada blok her zaman sığar.
                        let n = 16.min(deltas.len() - off);
                        deltas[off..off + n].copy_from_slice(&source[src..src + n]);
                        src += 16;
                    }
                }
            }
        }

        for elem in 0..count {
            let dst_elem = base + elem;
            let mut byte_group = 0;
            while byte_group < byte_stride {
                let channel = if version == 0 { 0 } else { channels[byte_group >> 2] };
                let channel_mode = channel & 3;
                ensure(channel_mode != 3, "kanal modu geçersiz")?;
                let dst = dst_elem * byte_stride;
                match channel_mode {
                    0 => {
                        for byte in byte_group..byte_group + 4 {
                            let delta = dezig(deltas[byte * count + elem] as u32);
                            let t = (temp[byte] as u32).wrapping_add(delta) & 0xff;
                            temp[byte] = t as u8;
                            target[dst + byte] = t as u8;
                        }
                    }
                    1 => {
                        let mut byte = byte_group;
                        while byte < byte_group + 4 {
                            let d = deltas[byte * count + elem] as u32 + ((deltas[(byte + 1) * count + elem] as u32) << 8);
                            let delta = dezig(d);
                            let t = ((temp[byte] as u32 + ((temp[byte + 1] as u32) << 8)).wrapping_add(delta)) & 0xffff;
                            temp[byte] = (t & 0xff) as u8;
                            temp[byte + 1] = (t >> 8) as u8;
                            target[dst + byte] = temp[byte];
                            target[dst + byte + 1] = temp[byte + 1];
                            byte += 2;
                        }
                    }
                    _ => {
                        let b = byte_group;
                        let delta = (deltas[b * count + elem] as u32)
                            | ((deltas[(b + 1) * count + elem] as u32) << 8)
                            | ((deltas[(b + 2) * count + elem] as u32) << 16)
                            | ((deltas[(b + 3) * count + elem] as u32) << 24);
                        let t = (temp[b] as u32) | ((temp[b + 1] as u32) << 8) | ((temp[b + 2] as u32) << 16) | ((temp[b + 3] as u32) << 24);
                        let rot = (channel >> 4) as u32;
                        let t = t ^ delta.rotate_right(rot);
                        for k in 0..4 {
                            temp[b + k] = (t >> (8 * k)) as u8;
                            target[dst + b + k] = temp[b + k];
                        }
                    }
                }
                byte_group += 4;
            }
        }
        base += max_block;
    }
    let padded = tail_size.max(if version == 0 { 32 } else { 24 });
    ensure(src + padded == source.len(), "vertex verisi uzunluğu tutarsız")?;
    apply_filter(&mut target, element_count, byte_stride, filter)?;
    Ok(target)
}

fn apply_filter(t: &mut [u8], n: usize, stride: usize, filter: &str) -> Res<()> {
    match filter {
        "OCTAHEDRAL" => {
            ensure(stride == 4 || stride == 8, "octahedral stride")?;
            let max_int = if stride == 4 { 127.0 } else { 32767.0 };
            for i in 0..n {
                let (mut x, mut y, one);
                if stride == 4 {
                    x = t[i * 4] as i8 as f64; y = t[i * 4 + 1] as i8 as f64; one = t[i * 4 + 2] as i8 as f64;
                } else {
                    let r = |k: usize| i16::from_le_bytes([t[i * 8 + k * 2], t[i * 8 + k * 2 + 1]]) as f64;
                    x = r(0); y = r(1); one = r(2);
                }
                x /= one; y /= one;
                let z = 1.0 - x.abs() - y.abs();
                let tt = (-z).max(0.0);
                x -= if x >= 0.0 { tt } else { -tt };
                y -= if y >= 0.0 { tt } else { -tt };
                let h = max_int / (x * x + y * y + z * z).sqrt();
                let (ox, oy, oz) = (js_round(x * h) as i64, js_round(y * h) as i64, js_round(z * h) as i64);
                if stride == 4 {
                    t[i * 4] = ox as i8 as u8; t[i * 4 + 1] = oy as i8 as u8; t[i * 4 + 2] = oz as i8 as u8;
                } else {
                    for (k, v) in [ox, oy, oz].into_iter().enumerate() {
                        t[i * 8 + k * 2..i * 8 + k * 2 + 2].copy_from_slice(&(v as i16).to_le_bytes());
                    }
                }
            }
        }
        "QUATERNION" => {
            ensure(stride == 8, "quaternion stride")?;
            for i in 0..n {
                let r = |t: &[u8], k: usize| i16::from_le_bytes([t[i * 8 + k * 2], t[i * 8 + k * 2 + 1]]);
                let input_w = r(t, 3) as i32;
                let max_c = (input_w & 3) as usize;
                let s = std::f64::consts::FRAC_1_SQRT_2 / (input_w | 3) as f64;
                let (x, y, z) = (r(t, 0) as f64 * s, r(t, 1) as f64 * s, r(t, 2) as f64 * s);
                let w = (1.0 - x * x - y * y - z * z).max(0.0).sqrt();
                let mut put = |k: usize, v: f64| {
                    let q = js_round(v * 32767.0) as i64 as i16;
                    t[i * 8 + k * 2..i * 8 + k * 2 + 2].copy_from_slice(&q.to_le_bytes());
                };
                put((max_c + 1) % 4, x); put((max_c + 2) % 4, y); put((max_c + 3) % 4, z); put(max_c, w);
            }
        }
        "EXPONENTIAL" => {
            ensure(stride % 4 == 0, "exponential stride")?;
            for i in 0..(stride * n) / 4 {
                let v = i32::from_le_bytes([t[i * 4], t[i * 4 + 1], t[i * 4 + 2], t[i * 4 + 3]]);
                let (exp, mant) = (v >> 24, (v << 8) >> 8);
                t[i * 4..i * 4 + 4].copy_from_slice(&((2f64.powi(exp) * mant as f64) as f32).to_le_bytes());
            }
        }
        "COLOR" => {
            ensure(stride == 4 || stride == 8, "color stride")?;
            color_filter(t, n, stride, ((1u64 << (stride * 2)) - 1) as f64);
        }
        _ => {}
    }
    Ok(())
}

fn color_filter(t: &mut [u8], n: usize, stride: usize, max_int: f64) {
    for e in 0..n {
        let comp = |t: &[u8], k: usize, signed: bool| -> f64 {
            if stride == 4 { let b = t[e * 4 + k]; if signed { b as i8 as f64 } else { b as f64 } }
            else { let v = u16::from_le_bytes([t[e * 8 + k * 2], t[e * 8 + k * 2 + 1]]); if signed { v as i16 as f64 } else { v as f64 } }
        };
        let (y, co, cg) = (comp(t, 0, false), comp(t, 1, true), comp(t, 2, true));
        let alpha_input = comp(t, 3, false) as u32;
        let alpha_bit = 31 - alpha_input.leading_zeros() as i32;
        let as_ = ((1i64 << (alpha_bit + 1)) - 1) as f64;
        let (r, g, b) = (y + co - cg, y + cg, y - co - cg);
        let mut a = (alpha_input & ((as_ as u32) >> 1)) as i64;
        a = (a << 1) | (a & 1);
        let ss = max_int / as_;
        let out = [js_round(r * ss), js_round(g * ss), js_round(b * ss), js_round(a as f64 * ss)];
        for (k, v) in out.iter().enumerate() {
            if stride == 4 { t[e * 4 + k] = *v as i64 as u8; }
            else { t[e * 8 + k * 2..e * 8 + k * 2 + 2].copy_from_slice(&(*v as i64 as u16).to_le_bytes()); }
        }
    }
}

fn push_fifo(fifo: &mut [u32], n: u32) {
    for i in (1..fifo.len()).rev() { fifo[i] = fifo[i - 1]; }
    fifo[0] = n;
}

struct Reader<'a> { source: &'a [u8], pos: usize }
impl Reader<'_> {
    fn leb(&mut self) -> Res<u32> {
        let (mut n, mut i) = (0u32, 0u32);
        loop {
            let b = at(self.source, self.pos)?;
            self.pos += 1;
            n |= ((b & 0x7f) as u32).checked_shl(i).unwrap_or(0);
            if b < 0x80 { return Ok(n); }
            i += 7;
        }
    }
}

pub fn decode_index_buffer(count: usize, byte_stride: usize, source: &[u8]) -> Res<Vec<u8>> {
    ensure(!source.is_empty() && source[0] == 0xe1, "index başlığı geçersiz")?;
    ensure(count % 3 == 0 && (byte_stride == 2 || byte_stride == 4), "index parametresi geçersiz")?;
    ensure(source.len() >= 0x10 + 1, "index verisi kısa")?;
    let tri = count / 3;
    let mut code_off = 1usize;
    let mut rd = Reader { source, pos: 1 + tri };
    let codeaux = source.len() - 0x10;
    let (mut next, mut last) = (0u32, 0u32);
    let mut edge = [0u32; 32];
    let mut vert = [0u32; 16];
    let mut out: Vec<u32> = Vec::with_capacity(count);
    for _ in 0..tri {
        let code = at(source, code_off)?; code_off += 1;
        let (b0, b1) = ((code >> 4) as usize, (code & 0x0f) as usize);
        if b0 < 0x0f {
            let (a, b) = (edge[b0 << 1], edge[(b0 << 1) + 1]);
            let c;
            if b1 == 0 { c = next; next += 1; push_fifo(&mut vert, c); }
            else if b1 < 0x0d { c = vert[b1]; }
            else if b1 == 0x0d { last = last.wrapping_sub(1); c = last; push_fifo(&mut vert, c); }
            else if b1 == 0x0e { last = last.wrapping_add(1); c = last; push_fifo(&mut vert, c); }
            else { let v = rd.leb()?; last = last.wrapping_add(dezig(v)); c = last; push_fifo(&mut vert, c); }
            push_fifo(&mut edge, b); push_fifo(&mut edge, c); push_fifo(&mut edge, c); push_fifo(&mut edge, a);
            out.extend_from_slice(&[a, b, c]);
        } else {
            let (a, b, c);
            if b1 < 0x0e {
                let e = at(source, codeaux + b1)?;
                let (z, w) = ((e >> 4) as usize, (e & 0x0f) as usize);
                a = next; next += 1;
                if z == 0 { b = next; next += 1; } else { b = vert[z - 1]; }
                if w == 0 { c = next; next += 1; } else { c = vert[w - 1]; }
                push_fifo(&mut vert, a);
                if z == 0 { push_fifo(&mut vert, b); }
                if w == 0 { push_fifo(&mut vert, c); }
            } else {
                let e = at(source, rd.pos)?; rd.pos += 1;
                if e == 0 { next = 0; }
                let (z, w) = ((e >> 4) as usize, (e & 0x0f) as usize);
                if b1 == 0x0e { a = next; next += 1; } else { let v = rd.leb()?; last = last.wrapping_add(dezig(v)); a = last; }
                if z == 0 { b = next; next += 1; }
                else if z == 0x0f { let v = rd.leb()?; last = last.wrapping_add(dezig(v)); b = last; }
                else { b = vert[z - 1]; }
                if w == 0 { c = next; next += 1; }
                else if w == 0x0f { let v = rd.leb()?; last = last.wrapping_add(dezig(v)); c = last; }
                else { c = vert[w - 1]; }
                push_fifo(&mut vert, a);
                if z == 0 || z == 0x0f { push_fifo(&mut vert, b); }
                if w == 0 || w == 0x0f { push_fifo(&mut vert, c); }
            }
            push_fifo(&mut edge, a); push_fifo(&mut edge, b); push_fifo(&mut edge, b);
            push_fifo(&mut edge, c); push_fifo(&mut edge, c); push_fifo(&mut edge, a);
            out.extend_from_slice(&[a, b, c]);
        }
    }
    Ok(pack_indices(&out, byte_stride))
}

pub fn decode_index_sequence(count: usize, byte_stride: usize, source: &[u8]) -> Res<Vec<u8>> {
    ensure(!source.is_empty() && source[0] == 0xd1, "dizi başlığı geçersiz")?;
    ensure(byte_stride == 2 || byte_stride == 4, "dizi stride")?;
    let mut rd = Reader { source, pos: 1 };
    let mut last = [0u32; 2];
    let mut out = Vec::with_capacity(count);
    for _ in 0..count {
        let v = rd.leb()?;
        let b = (v & 1) as usize;
        last[b] = last[b].wrapping_add(dezig(v >> 1));
        out.push(last[b]);
    }
    Ok(pack_indices(&out, byte_stride))
}

fn pack_indices(values: &[u32], stride: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(values.len() * stride);
    for v in values {
        if stride == 2 { out.extend_from_slice(&(*v as u16).to_le_bytes()); } else { out.extend_from_slice(&v.to_le_bytes()); }
    }
    out
}

/// glTF `EXT_meshopt_compression` modları: ATTRIBUTES | TRIANGLES | INDICES.
pub fn decode_gltf_buffer(count: usize, size: usize, source: &[u8], mode: &str, filter: &str) -> Res<Vec<u8>> {
    match mode {
        "ATTRIBUTES" => decode_vertex_buffer(count, size, source, filter),
        "TRIANGLES" => decode_index_buffer(count, size, source),
        "INDICES" => decode_index_sequence(count, size, source),
        _ => Err(MeshoptError("bilinmeyen mod")),
    }
}
