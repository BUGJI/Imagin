use std::fs;
use std::path::Path;

pub(crate) fn write_valid_webp_header(path: &Path) {
    let mut data = Vec::new();
    data.extend_from_slice(b"RIFF");
    data.extend_from_slice(&22u32.to_le_bytes());
    data.extend_from_slice(b"WEBP");
    data.extend_from_slice(b"VP8 ");
    data.extend_from_slice(&10u32.to_le_bytes());
    data.extend_from_slice(&[0, 0, 0]); // frame tag
    data.extend_from_slice(&[0x9D, 0x01, 0x2A]); // VP8 start code
    data.extend_from_slice(&1u16.to_le_bytes()); // width
    data.extend_from_slice(&1u16.to_le_bytes()); // height
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(path, data).unwrap();
}
