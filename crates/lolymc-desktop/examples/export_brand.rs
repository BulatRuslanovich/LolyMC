//! Regenerate the icons used for installers and desktop shortcuts.
#[path = "../src/brand.rs"]
mod brand;
use image::{ExtendedColorType, ImageEncoder, codecs::png::PngEncoder};
use std::{fs, path::Path};

const SIZES: [u32; 7] = [16, 24, 32, 48, 64, 128, 256];

fn png(edge: u32) -> Vec<u8> {
    let mut image = Vec::new();
    PngEncoder::new(&mut image)
        .write_image(&brand::logo(edge), edge, edge, ExtendedColorType::Rgba8)
        .unwrap();
    image
}

fn ico() -> Vec<u8> {
    // ICONDIR followed by one ICONDIRENTRY per embedded PNG.
    let mut header = vec![0, 0, 1, 0, SIZES.len() as u8, 0];
    let mut offset = (6 + 16 * SIZES.len()) as u32;
    let mut data = Vec::new();
    for size in SIZES {
        let bytes = png(size);
        header.extend_from_slice(&[size as u8, size as u8, 0, 0, 1, 0, 32, 0]);
        header.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
        header.extend_from_slice(&offset.to_le_bytes());
        offset += bytes.len() as u32;
        data.extend(bytes);
    }
    header.extend(data);
    header
}

fn main() -> std::io::Result<()> {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets");
    fs::create_dir_all(&folder)?;
    fs::write(folder.join("lolymc.ico"), ico())?;
    fs::write(folder.join("lolymc.png"), png(256))
}

#[test]
fn windows_icon_contains_readable_normal_and_high_dpi_sizes() {
    let icon = ico();
    for (i, expected) in SIZES.into_iter().enumerate() {
        let index = 6 + 16 * i;
        let size = u32::from_le_bytes(icon[index + 8..index + 12].try_into().unwrap()) as usize;
        let at = u32::from_le_bytes(icon[index + 12..index + 16].try_into().unwrap()) as usize;
        let bitmap = image::load_from_memory(&icon[at..at + size])
            .unwrap()
            .into_rgba8();
        assert_eq!(bitmap.dimensions(), (expected, expected));
        assert_eq!(bitmap.get_pixel(0, 0).0[3], 0);
        // Both the upright and the floating pixel should survive rasterization.
        for (x, y) in [(10, 21), (43, 19)] {
            assert!(bitmap.get_pixel(x * expected / 56, y * expected / 56).0[3] > 200)
        }
    }
}
