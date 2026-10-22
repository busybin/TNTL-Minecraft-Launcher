//! Skin image checks and local skin files.

use std::path::Path;

use crate::AuthError;
use crate::store::{cape_path, skin_path, skins_dir};

/// Width and height from a PNG header.
pub fn png_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    const SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
    if bytes.len() < 24 || bytes[..8] != SIGNATURE || &bytes[12..16] != b"IHDR" {
        return None;
    }
    let width = u32::from_be_bytes(bytes[16..20].try_into().ok()?);
    let height = u32::from_be_bytes(bytes[20..24].try_into().ok()?);
    (width > 0 && height > 0).then_some((width, height))
}

/// A Minecraft skin is 64x64 (or an HD multiple) and may be the legacy
/// 64x32 layout.
pub fn validate_skin(bytes: &[u8]) -> Result<(u32, u32), AuthError> {
    let (width, height) =
        png_dimensions(bytes).ok_or_else(|| AuthError::InvalidSkin("the file is not a PNG image".to_string()))?;
    if width % 64 != 0 || width > 1024 {
        return Err(AuthError::InvalidSkin(format!(
            "width {width} is not a multiple of 64 (64, 128, 256 ... 1024)"
        )));
    }
    if height != width && height * 2 != width {
        return Err(AuthError::InvalidSkin(format!(
            "{width}x{height} is neither square nor the legacy 64x32 layout"
        )));
    }
    Ok((width, height))
}

pub fn is_legacy_skin(width: u32, _height: u32) -> bool {
    width == 64
}

pub fn read_skin(root: &Path, id: &str) -> Option<Vec<u8>> {
    std::fs::read(skin_path(root, id)).ok()
}

pub fn write_skin(root: &Path, id: &str, bytes: &[u8]) -> Result<std::path::PathBuf, AuthError> {
    let dir = skins_dir(root);
    std::fs::create_dir_all(&dir).map_err(|error| crate::io_error(&dir, error))?;
    let path = skin_path(root, id);
    std::fs::write(&path, bytes).map_err(|error| crate::io_error(&path, error))?;
    Ok(path)
}

pub fn remove_skin(root: &Path, id: &str) {
    let _ = std::fs::remove_file(skin_path(root, id));
}

pub fn read_cape(root: &Path, id: &str) -> Option<Vec<u8>> {
    std::fs::read(cape_path(root, id)).ok()
}

pub fn write_cape(root: &Path, id: &str, bytes: &[u8]) -> Result<std::path::PathBuf, AuthError> {
    let dir = skins_dir(root);
    std::fs::create_dir_all(&dir).map_err(|error| crate::io_error(&dir, error))?;
    let path = cape_path(root, id);
    std::fs::write(&path, bytes).map_err(|error| crate::io_error(&path, error))?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(width: u32, height: u32) -> Vec<u8> {
        let mut bytes = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 13];
        bytes.extend_from_slice(b"IHDR");
        bytes.extend_from_slice(&width.to_be_bytes());
        bytes.extend_from_slice(&height.to_be_bytes());
        bytes
    }

    #[test]
    fn accepts_square_and_legacy_skins() {
        assert_eq!(validate_skin(&png(64, 64)).unwrap(), (64, 64));
        assert_eq!(validate_skin(&png(64, 32)).unwrap(), (64, 32));
        assert_eq!(validate_skin(&png(128, 128)).unwrap(), (128, 128));
    }

    #[test]
    fn rejects_bad_images() {
        assert!(validate_skin(b"not a png").is_err());
        assert!(validate_skin(&png(80, 80)).is_err());
        assert!(validate_skin(&png(64, 20)).is_err());
    }
}
