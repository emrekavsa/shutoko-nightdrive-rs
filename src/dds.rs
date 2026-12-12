use wgpu::TextureFormat;

pub struct DdsTexture {
    pub width: u32,
    pub height: u32,
    pub mip_count: u32,
    pub format: TextureFormat,
    pub block_size: u32, // 4 for BCn, 1 for uncompressed
    pub bytes_per_block: u32,
    pub data_offset: usize,
}

fn u32_le(b: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
}

pub fn parse_dds(bytes: &[u8], srgb: bool) -> Result<DdsTexture, String> {
    if bytes.len() < 128 || &bytes[0..4] != b"DDS " {
        return Err("Invalid DDS magic".into());
    }
    let height = u32_le(bytes, 12);
    let width = u32_le(bytes, 16);
    let mip_count = u32_le(bytes, 28).max(1);
    let pf_flags = u32_le(bytes, 80);
    let fourcc = &bytes[84..88];

    let mut data_offset = 128usize;
    let (format, block_size, bytes_per_block) = if (pf_flags & 0x4) != 0 {
        match fourcc {
            b"DXT1" => (
                if srgb { TextureFormat::Bc1RgbaUnormSrgb } else { TextureFormat::Bc1RgbaUnorm },
                4,
                8,
            ),
            b"DXT3" => (
                if srgb { TextureFormat::Bc2RgbaUnormSrgb } else { TextureFormat::Bc2RgbaUnorm },
                4,
                16,
            ),
            b"DXT5" => (
                if srgb { TextureFormat::Bc3RgbaUnormSrgb } else { TextureFormat::Bc3RgbaUnorm },
                4,
                16,
            ),
            b"ATI1" | b"BC4U" => (TextureFormat::Bc4RUnorm, 4, 8),
            b"ATI2" | b"BC5U" => (TextureFormat::Bc5RgUnorm, 4, 16),
            b"DX10" => {
                if bytes.len() < 148 {
                    return Err("Truncated DX10 DDS header".into());
                }
                data_offset = 148;
                let dxgi = u32_le(bytes, 128);
                match dxgi {
                    70 | 71 => (
                        if srgb { TextureFormat::Bc1RgbaUnormSrgb } else { TextureFormat::Bc1RgbaUnorm },
                        4,
                        8,
                    ),
                    72 => (TextureFormat::Bc1RgbaUnormSrgb, 4, 8),
                    73 | 74 => (
                        if srgb { TextureFormat::Bc2RgbaUnormSrgb } else { TextureFormat::Bc2RgbaUnorm },
                        4,
                        16,
                    ),
                    75 => (TextureFormat::Bc2RgbaUnormSrgb, 4, 16),
                    76 | 77 => (
                        if srgb { TextureFormat::Bc3RgbaUnormSrgb } else { TextureFormat::Bc3RgbaUnorm },
                        4,
                        16,
                    ),
                    78 => (TextureFormat::Bc3RgbaUnormSrgb, 4, 16),
                    79 | 80 => (TextureFormat::Bc4RUnorm, 4, 8),
                    82 | 83 => (TextureFormat::Bc5RgUnorm, 4, 16),
                    97 | 98 => (
                        if srgb { TextureFormat::Bc7RgbaUnormSrgb } else { TextureFormat::Bc7RgbaUnorm },
                        4,
                        16,
                    ),
                    99 => (TextureFormat::Bc7RgbaUnormSrgb, 4, 16),
                    28 => (
                        if srgb { TextureFormat::Rgba8UnormSrgb } else { TextureFormat::Rgba8Unorm },
                        1,
                        4,
                    ),
                    29 => (TextureFormat::Rgba8UnormSrgb, 1, 4),
                    87 => (
                        if srgb { TextureFormat::Bgra8UnormSrgb } else { TextureFormat::Bgra8Unorm },
                        1,
                        4,
                    ),
                    91 => (TextureFormat::Bgra8UnormSrgb, 1, 4),
                    other => return Err(format!("Unsupported DXGI format {other}")),
                }
            }
            other => return Err(format!("Unsupported DDS FourCC {:?}", other)),
        }
    } else {
        let bit_count = u32_le(bytes, 88);
        let r_mask = u32_le(bytes, 92);
        if bit_count == 32 {
            let is_bgra = r_mask == 0x00ff0000;
            let fmt = match (is_bgra, srgb) {
                (true, true) => TextureFormat::Bgra8UnormSrgb,
                (true, false) => TextureFormat::Bgra8Unorm,
                (false, true) => TextureFormat::Rgba8UnormSrgb,
                (false, false) => TextureFormat::Rgba8Unorm,
            };
            (fmt, 1, 4)
        } else {
            return Err(format!("Unsupported uncompressed DDS bit count {bit_count}"));
        }
    };

    // Cap mip count to what actually fits in the buffer and satisfies WebGPU BCn alignment
    let mut valid_mips = 0u32;
    let mut cursor = data_offset;
    let mut w = width;
    let mut h = height;
    for _ in 0..mip_count {
        let bw = w.div_ceil(block_size);
        let bh = h.div_ceil(block_size);
        let mip_bytes = (bw * bh * bytes_per_block) as usize;
        if cursor + mip_bytes > bytes.len() {
            break;
        }
        cursor += mip_bytes;
        valid_mips += 1;
        if w == 1 && h == 1 {
            break;
        }
        w = (w / 2).max(1);
        h = (h / 2).max(1);
    }

    if valid_mips == 0 {
        return Err("DDS contains no complete mip levels".into());
    }

    Ok(DdsTexture {
        width,
        height,
        mip_count: valid_mips,
        format,
        block_size,
        bytes_per_block,
        data_offset,
    })
}
