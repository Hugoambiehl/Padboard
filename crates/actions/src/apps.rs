//! Installed applications, for the editor's application picker (#47):
//! Windows' Start menu applications (`shell:AppsFolder`, Microsoft Store
//! apps included), Linux's `.desktop` entries. Each comes with the `open`
//! target that starts it and, when found, its icon (shown in the picker
//! only: buttons keep Lucide icons).

/// An application the user can pick.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstalledApp {
    /// Its name, in the system's language.
    pub name: String,
    /// The `open` target that starts it: `shell:AppsFolder\<id>` on
    /// Windows, the `.desktop` file on Linux.
    pub target: String,
    pub icon: Option<AppIcon>,
}

/// An application icon, as an image file.
#[derive(Clone, PartialEq, Eq)]
pub struct AppIcon {
    /// `image/png` or `image/svg+xml`.
    pub mime: &'static str,
    pub bytes: Vec<u8>,
}

impl std::fmt::Debug for AppIcon {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "AppIcon({}, {} bytes)", self.mime, self.bytes.len())
    }
}

/// Largest icon file read, in bytes (some SVGs are huge).
pub const MAX_ICON_BYTES: usize = 256 * 1024;

/// The installed applications, sorted by name. Blocking (reads many small
/// files, or asks the Windows shell): call it from a blocking thread.
#[must_use]
pub fn installed_apps() -> Vec<InstalledApp> {
    #[cfg(target_os = "linux")]
    let mut apps = crate::linux::apps::list();
    #[cfg(windows)]
    let mut apps = crate::win::apps::list();
    #[cfg(not(any(target_os = "linux", windows)))]
    let mut apps: Vec<InstalledApp> = Vec::new();
    apps.sort_by_cached_key(|a| a.name.to_lowercase());
    apps
}

/// A minimal PNG encoder (stored deflate blocks, no compression) for the
/// icons Windows gives as pixels: a 32×32 icon is 4 KiB either way.
#[cfg(any(windows, test))]
pub(crate) mod png {
    fn crc32(data: &[u8]) -> u32 {
        let mut crc = 0xFFFF_FFFFu32;
        for &byte in data {
            crc ^= u32::from(byte);
            for _ in 0..8 {
                crc = if crc & 1 == 1 {
                    (crc >> 1) ^ 0xEDB8_8320
                } else {
                    crc >> 1
                };
            }
        }
        !crc
    }

    fn adler32(data: &[u8]) -> u32 {
        let (mut a, mut b) = (1u32, 0u32);
        for &byte in data {
            a = (a + u32::from(byte)) % 65521;
            b = (b + a) % 65521;
        }
        (b << 16) | a
    }

    fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
        let len = u32::try_from(data.len()).unwrap_or(u32::MAX);
        out.extend_from_slice(&len.to_be_bytes());
        let start = out.len();
        out.extend_from_slice(kind);
        out.extend_from_slice(data);
        let crc = crc32(&out[start..]);
        out.extend_from_slice(&crc.to_be_bytes());
    }

    /// Encodes `rgba` (`width × height × 4` bytes, rows top to bottom).
    #[must_use]
    pub fn encode(width: u32, height: u32, rgba: &[u8]) -> Vec<u8> {
        let row = width as usize * 4;
        // Each row starts with filter type 0 (none).
        let mut raw = Vec::with_capacity((row + 1) * height as usize);
        for line in rgba.chunks(row).take(height as usize) {
            raw.push(0);
            raw.extend_from_slice(line);
        }
        let mut zlib = vec![0x78, 0x01];
        let mut blocks = raw.chunks(0xFFFF).peekable();
        if blocks.peek().is_none() {
            zlib.extend_from_slice(&[1, 0, 0, 0xFF, 0xFF]);
        }
        while let Some(block) = blocks.next() {
            zlib.push(u8::from(blocks.peek().is_none()));
            let len = u16::try_from(block.len()).unwrap_or(u16::MAX);
            zlib.extend_from_slice(&len.to_le_bytes());
            zlib.extend_from_slice(&(!len).to_le_bytes());
            zlib.extend_from_slice(block);
        }
        zlib.extend_from_slice(&adler32(&raw).to_be_bytes());

        let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
        let mut header = Vec::with_capacity(13);
        header.extend_from_slice(&width.to_be_bytes());
        header.extend_from_slice(&height.to_be_bytes());
        header.extend_from_slice(&[8, 6, 0, 0, 0]); // 8 bits, RGBA
        chunk(&mut out, b"IHDR", &header);
        chunk(&mut out, b"IDAT", &zlib);
        chunk(&mut out, b"IEND", &[]);
        out
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn checksums_match_known_values() {
            assert_eq!(crc32(b"IEND"), 0xAE42_6082);
            assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
            assert_eq!(adler32(b"Wikipedia"), 0x11E6_0398);
        }

        #[test]
        fn encodes_a_well_formed_png() {
            let pixels: Vec<u8> = (0..2 * 3 * 4).map(|i| i as u8).collect();
            let png = encode(2, 3, &pixels);
            assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
            assert!(png.ends_with(&[0, 0, 0, 0, b'I', b'E', b'N', b'D', 0xAE, 0x42, 0x60, 0x82]));
            // IHDR: 2 × 3, RGBA.
            assert_eq!(&png[16..24], &[0, 0, 0, 2, 0, 0, 0, 3]);
            assert_eq!(png[25], 6);
            // One stored block holding the 3 filtered rows (3 × 9 bytes).
            let idat = &png[33..];
            assert_eq!(&idat[4..8], b"IDAT");
            assert_eq!(&idat[8..11], &[0x78, 0x01, 1]);
            assert_eq!(u16::from_le_bytes([idat[11], idat[12]]), 27);
        }
    }
}
