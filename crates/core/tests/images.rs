use std::io::Cursor;

use dropfold_core::images::{Converted, ImageError, convert};
use dropfold_core::settings::{Color, Format, Images, Metadata};
use image::{DynamicImage, ImageDecoder, ImageEncoder, ImageFormat, ImageReader, RgbaImage};

/// Detailed enough that quality changes the size.
fn picture(width: u32, height: u32, alpha: u8) -> RgbaImage {
    RgbaImage::from_fn(width, height, |x, y| {
        let noise = (x.wrapping_mul(2_654_435_761) ^ y.wrapping_mul(40_503)) >> 27;
        image::Rgba([(x * 255 / width) as u8, (y * 255 / height) as u8, (noise * 8) as u8, alpha])
    })
}

fn file(image: &RgbaImage, format: ImageFormat) -> Vec<u8> {
    let mut out = Cursor::new(Vec::new());
    let image = DynamicImage::from(image.clone());
    match format {
        ImageFormat::Jpeg => image.to_rgb8().write_to(&mut out, format),
        _ => image.write_to(&mut out, format),
    }
    .unwrap();
    out.into_inner()
}

/// A TIFF block with an orientation and a GPS directory holding a recognisable marker.
fn exif(orientation: u8) -> Vec<u8> {
    let mut e = b"II*\0\x08\0\0\0\x02\0".to_vec();
    e.extend([0x12, 0x01, 3, 0, 1, 0, 0, 0, orientation, 0, 0, 0]);
    e.extend([0x25, 0x88, 4, 0, 1, 0, 0, 0, 38, 0, 0, 0]);
    e.extend([0, 0, 0, 0]);
    assert_eq!(e.len(), 38);
    e.extend([1, 0, 0x1d, 0, 2, 0, 11, 0, 0, 0, 56, 0, 0, 0, 0, 0, 0, 0]);
    e.extend(b"2026:12:27\0");
    e
}

fn jpeg_with_exif(image: &RgbaImage, exif: Vec<u8>) -> Vec<u8> {
    let mut out = Vec::new();
    let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 95);
    encoder.set_exif_metadata(exif).unwrap();
    let rgb = DynamicImage::from(image.clone()).to_rgb8();
    encoder.write_image(&rgb, rgb.width(), rgb.height(), image::ExtendedColorType::Rgb8).unwrap();
    out
}

fn settings(change: impl FnOnce(&mut Images)) -> Images {
    let mut s = Images::default();
    change(&mut s);
    s
}

fn size(converted: &Converted, index: usize) -> (u32, u32) {
    let data = &converted.outputs[index].data;
    if data.get(4..8) == Some(b"ftyp") {
        let info = heifer::read_info(data).unwrap();
        return (info.width, info.height);
    }
    ImageReader::new(Cursor::new(data)).with_guessed_format().unwrap().into_dimensions().unwrap()
}

fn contains(data: &[u8], needle: &[u8]) -> bool {
    data.windows(needle.len()).any(|w| w == needle)
}

#[test]
fn converts_every_input_to_every_format() {
    let image = picture(120, 80, 255);
    let heic = heifer::encode_rgba8(120, 80, image.as_raw(), &avif()).unwrap();
    let inputs = [
        ("jpg", file(&image, ImageFormat::Jpeg)),
        ("png", file(&image, ImageFormat::Png)),
        ("tiff", file(&image, ImageFormat::Tiff)),
        ("bmp", file(&image, ImageFormat::Bmp)),
        ("gif", file(&image, ImageFormat::Gif)),
        ("webp", file(&image, ImageFormat::WebP)),
        ("avif", heic),
    ];
    for (extension, bytes) in &inputs {
        for (format, suffix) in [(Format::Webp, ".webp"), (Format::Avif, ".avif"), (Format::Jpeg, ".jpg")] {
            let done = convert(bytes, extension, &settings(|s| s.format = format)).unwrap();
            assert_eq!(done.outputs.len(), 1);
            assert_eq!(done.outputs[0].suffix, suffix);
            assert_eq!(size(&done, 0), (120, 80), "{extension} to {suffix}");
        }
    }
}

fn avif() -> heifer::EncodeOptions {
    heifer::EncodeOptions::new().with_codec(heifer::EncodeCodec::Av1).with_quality(80)
}

#[test]
fn location_is_removed_from_every_format() {
    let photo = jpeg_with_exif(&picture(64, 48, 255), exif(1));
    for format in [Format::Webp, Format::Avif, Format::Jpeg] {
        let run = |metadata| {
            let s = settings(|s| (s.format, s.metadata) = (format, metadata));
            convert(&photo, "jpg", &s).unwrap().outputs.remove(0).data
        };
        assert!(contains(&run(Metadata::Keep), b"2026:12:27"), "{format:?} keeps details");
        assert!(!contains(&run(Metadata::NoLocation), b"2026:12:27"), "{format:?} leaks the location");
        assert!(contains(&run(Metadata::NoLocation), b"II*\0"), "{format:?} keeps other details");
        assert!(!contains(&run(Metadata::Strip), b"II*\0"), "{format:?} keeps nothing");
    }
}

#[test]
fn rotation_is_baked_in_once() {
    let photo = jpeg_with_exif(&picture(64, 48, 255), exif(6));
    let done = convert(&photo, "jpg", &Images::default()).unwrap();
    assert_eq!(size(&done, 0), (48, 64));
    let mut decoder =
        ImageReader::new(Cursor::new(&done.outputs[0].data)).with_guessed_format().unwrap().into_decoder().unwrap();
    assert_eq!(decoder.orientation().unwrap(), image::metadata::Orientation::NoTransforms);
}

#[test]
fn auto_keeps_the_smallest_and_never_drops_transparency() {
    let opaque =
        convert(&file(&picture(200, 150, 255), ImageFormat::Png), "png", &settings(|s| s.format = Format::Auto))
            .unwrap();
    assert!(opaque.note.starts_with("Auto: "));
    assert_eq!(opaque.note.matches('<').count(), 2);

    let clear =
        convert(&file(&picture(200, 150, 90), ImageFormat::Png), "png", &settings(|s| s.format = Format::Auto))
            .unwrap();
    assert!(!clear.note.contains("JPEG"));
}

#[test]
fn transparency_survives_or_turns_white() {
    let clear = file(&RgbaImage::from_pixel(32, 32, image::Rgba([255, 0, 0, 0])), ImageFormat::Png);
    let webp = convert(&clear, "png", &Images::default()).unwrap();
    assert_eq!(image::load_from_memory(&webp.outputs[0].data).unwrap().to_rgba8().get_pixel(5, 5)[3], 0);
    let avif = convert(&clear, "png", &settings(|s| s.format = Format::Avif)).unwrap();
    assert!(heifer::read_info(&avif.outputs[0].data).unwrap().has_alpha);
    let jpeg = convert(&clear, "png", &settings(|s| s.format = Format::Jpeg)).unwrap();
    let pixel = *image::load_from_memory(&jpeg.outputs[0].data).unwrap().to_rgb8().get_pixel(5, 5);
    assert!(pixel.0.iter().all(|c| *c > 250), "{pixel:?}");
    assert!(jpeg.note.contains("flattened"));
}

#[test]
fn target_size_is_respected_or_reported() {
    let photo = file(&picture(900, 700, 255), ImageFormat::Png);
    let done = convert(&photo, "png", &settings(|s| s.target_size_kb = 40)).unwrap();
    assert!(done.outputs[0].data.len() <= 40 * 1024, "{}", done.outputs[0].data.len());
    let done = convert(&photo, "png", &settings(|s| s.target_size_kb = 1)).unwrap();
    assert!(done.outputs[0].data.len() <= 1024 || done.note.contains("couldn't reach 1 KB"));
}

#[test]
fn makes_extra_sizes_and_fallback() {
    let photo = file(&picture(1000, 500, 255), ImageFormat::Png);
    let s = settings(|s| {
        s.max_dimension = 800;
        s.responsive_widths = vec![320, 640, 1200];
        s.jpeg_fallback = true;
    });
    let done = convert(&photo, "png", &s).unwrap();
    let names: Vec<_> = done.outputs.iter().map(|o| o.suffix.as_str()).collect();
    assert_eq!(names, [".webp", "-320w.webp", "-640w.webp", ".jpg"]);
    assert_eq!([size(&done, 0), size(&done, 1), size(&done, 2)], [(800, 400), (320, 160), (640, 320)]);
    assert!(done.note.contains("resized to 800×400"));
}

#[test]
fn lossless_png_is_pixel_perfect() {
    let image = picture(100, 60, 255);
    let done = convert(&file(&image, ImageFormat::Png), "PNG", &settings(|s| s.png_lossless = true)).unwrap();
    assert_eq!(image::load_from_memory(&done.outputs[0].data).unwrap().to_rgba8(), image);
}

#[test]
fn skips_when_the_original_is_smaller() {
    let tiny = convert(&file(&picture(300, 200, 255), ImageFormat::Png), "png", &Images::default()).unwrap();
    let s = settings(|s| (s.skip_if_larger, s.webp_quality) = (true, 100));
    assert!(matches!(convert(&tiny.outputs[0].data, "webp", &s), Err(ImageError::Skip(_))));
}

#[test]
fn animations_stay_animated() {
    let mut gif = Vec::new();
    {
        let mut encoder = image::codecs::gif::GifEncoder::new(&mut gif);
        encoder.set_repeat(image::codecs::gif::Repeat::Infinite).unwrap();
        for shade in [0, 120, 240] {
            let frame = RgbaImage::from_pixel(40, 30, image::Rgba([shade, 50, 90, 255]));
            let delay = image::Delay::from_numer_denom_ms(100, 1);
            encoder.encode_frame(image::Frame::from_parts(frame, 0, 0, delay)).unwrap();
        }
    }
    for format in [Format::Webp, Format::Auto, Format::Jpeg] {
        let done = convert(&gif, "gif", &settings(|s| s.format = format)).unwrap();
        assert_eq!(done.outputs[0].suffix, ".webp");
        let decoder = image::codecs::webp::WebPDecoder::new(Cursor::new(&done.outputs[0].data)).unwrap();
        assert!(decoder.has_animation());
    }
    let avif = convert(&gif, "gif", &settings(|s| s.format = Format::Avif)).unwrap();
    assert_eq!(heifer::read_sequence(&avif.outputs[0].data).unwrap().unwrap().frames.len(), 3);
}

#[test]
fn colours_convert_to_srgb() {
    let mut png = Vec::new();
    let mut encoder = image::codecs::png::PngEncoder::new(&mut png);
    encoder.set_icc_profile(moxcms::ColorProfile::new_display_p3().encode().unwrap()).unwrap();
    encoder.write_image(&[200, 60, 40].repeat(64), 8, 8, image::ExtendedColorType::Rgb8).unwrap();
    let s = settings(|s| (s.color, s.png_lossless) = (Color::Srgb, true));
    let done = convert(&png, "png", &s).unwrap();
    assert!(done.note.contains("converted to sRGB"));
    assert!(!contains(&done.outputs[0].data, b"ICCP"));
    // Display P3 is wider, so the same red needs a stronger sRGB value.
    assert!(image::load_from_memory(&done.outputs[0].data).unwrap().to_rgb8().get_pixel(2, 2)[0] > 205);
    let kept = convert(&png, "png", &Images::default()).unwrap();
    assert!(contains(&kept.outputs[0].data, b"ICCP"));
}

#[test]
fn refuses_damaged_and_oversized_files() {
    let photo = file(&picture(200, 200, 255), ImageFormat::Png);
    for bytes in [&b"not an image"[..], &[], &photo[..photo.len() / 2]] {
        assert!(matches!(convert(bytes, "png", &Images::default()), Err(ImageError::Damaged(_))));
    }
    // Its preview is complete, but the picture itself is cut off.
    let photo = jpeg_with_exif(&picture(200, 200, 255), [exif(1), vec![0xff, 0xd9]].concat());
    assert!(convert(&photo, "jpg", &Images::default()).is_ok());
    let with_more_behind = [&photo[..], b"motion photo"].concat();
    assert!(convert(&with_more_behind, "jpg", &Images::default()).is_ok());
    for end in [photo.len() * 9 / 10, photo.len() - 2] {
        assert!(matches!(convert(&photo[..end], "jpg", &Images::default()), Err(ImageError::Damaged(_))));
    }
    let mut huge = file(&picture(8, 8, 255), ImageFormat::Bmp);
    huge[18..22].copy_from_slice(&60_000i32.to_le_bytes());
    huge[22..26].copy_from_slice(&60_000i32.to_le_bytes());
    assert!(matches!(convert(&huge, "bmp", &Images::default()), Err(ImageError::TooLarge)));
}
