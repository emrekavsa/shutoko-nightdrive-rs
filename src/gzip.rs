//! gzip açma (web/vendor/src/gzip.js): gzip değilse girdi olduğu gibi döner.
pub fn gunzip(bytes: &[u8]) -> Result<Vec<u8>, String> {
    if bytes.len() < 18 || bytes[0] != 0x1f || bytes[1] != 0x8b {
        return Ok(bytes.to_vec());
    }
    if bytes[2] != 8 { return Err("gzip: bilinmeyen sıkıştırma".into()); }
    let flags = bytes[3];
    let mut pos = 10usize;
    if flags & 4 != 0 { let n = u16::from_le_bytes([bytes[pos], bytes[pos + 1]]) as usize; pos += 2 + n; }
    for bit in [8u8, 16u8] {
        if flags & bit != 0 { while *bytes.get(pos).ok_or("gzip: başlık taştı")? != 0 { pos += 1; } pos += 1; }
    }
    if flags & 2 != 0 { pos += 2; }
    let body = bytes.get(pos..bytes.len() - 8).ok_or("gzip: gövde yok")?;
    miniz_oxide::inflate::decompress_to_vec(body).map_err(|e| format!("gzip: {e:?}"))
}
