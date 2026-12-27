//! Image conversion to WebP, AVIF or JPEG.
//!
//! Decoding and encoding are pure Rust, so every platform gives the same result.

use std::io::Cursor;

use fast_image_resize::{FilterType, PixelType, ResizeAlg, ResizeOptions, Resizer, images as fir};
use image::{
    AnimationDecoder, DynamicImage, ImageDecoder, ImageFormat, RgbaImage,
    codecs::{gif::GifDecoder, webp::WebPDecoder},
    metadata::{LoopCount, Orientation},
};

use crate::naming::human_size;
use crate::settings::{Color, Effort, Format, Images, Metadata};

/// Extensions this module reads.
pub const EXTENSIONS: [&str; 12] =
    ["heic", "heif", "hif", "jpg", "jpeg", "png", "tif", "tiff", "bmp", "gif", "avif", "webp"];
/// Formats browsers show already; only for these can the original beat the result.
const WEB_NATIVE: [&str; 6] = ["jpg", "jpeg", "png", "gif", "webp", "avif"];

/// Larger images are refused: a small file can claim to be huge ("decompression bomb").
pub const MAX_PIXELS: u64 = 178_956_970;
/// Below this quality the image is shrunk instead.
const MIN_TARGET_QUALITY: u32 = 30;

#[derive(Debug, thiserror::Error)]
pub enum ImageError {
    /// Nothing went wrong, but there is nothing to convert.
    #[error("{0}")]
    Skip(String),
    #[error("Not a valid image, or the file is damaged")]
    Damaged(#[source] Box<dyn std::error::Error + Send + Sync>),
    #[error("The image is too large to process safely")]
    TooLarge,
    #[error("Couldn't create the {0} file")]
    Encode(&'static str, #[source] Box<dyn std::error::Error + Send + Sync>),
}

type Result<T> = std::result::Result<T, ImageError>;

fn damaged(e: impl Into<Box<dyn std::error::Error + Send + Sync>>) -> ImageError {
    ImageError::Damaged(e.into())
}

/// A format that can be written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Codec {
    Webp,
    Avif,
    Jpeg,
}

impl Codec {
    pub const ALL: [Self; 3] = [Self::Webp, Self::Avif, Self::Jpeg];

    pub fn label(self) -> &'static str {
        match self {
            Self::Webp => "WebP",
            Self::Avif => "AVIF",
            Self::Jpeg => "JPEG",
        }
    }

    pub fn extension(self) -> &'static str {
        match self {
            Self::Webp => ".webp",
            Self::Avif => ".avif",
            Self::Jpeg => ".jpg",
        }
    }

    fn max_side(self) -> u32 {
        match self {
            Self::Webp => 16_383,
            Self::Avif => 65_536,
            Self::Jpeg => 65_500,
        }
    }

    fn quality(self, s: &Images) -> u32 {
        match self {
            Self::Webp => s.webp_quality,
            Self::Avif => s.avif_quality,
            Self::Jpeg => s.jpeg_quality,
        }
    }
}

/// One file made from an image.
#[derive(Debug)]
pub struct Output {
    pub data: Vec<u8>,
    /// Appended to the file's stem, such as `.webp` or `-800w.webp`.
    pub suffix: String,
    pub label: String,
}

#[derive(Debug)]
pub struct Converted {
    /// The main result first.
    pub outputs: Vec<Output>,
    pub note: String,
    pub width: u32,
    pub height: u32,
}

#[derive(Default)]
struct Tags {
    icc: Option<Vec<u8>>,
    exif: Option<Vec<u8>>,
    xmp: Option<Vec<u8>>,
}

struct Decoded {
    pixels: RgbaImage,
    tags: Tags,
}

struct Animation {
    /// Each frame with the time it is shown, in milliseconds.
    frames: Vec<(RgbaImage, u32)>,
    /// 0 repeats forever.
    loops: u32,
}

fn check_size(width: u32, height: u32) -> Result<()> {
    if u64::from(width) * u64::from(height) > MAX_PIXELS { Err(ImageError::TooLarge) } else { Ok(()) }
}

/// Whether a JPEG's picture data reaches its end. The decoder fills whatever is missing with
/// grey, so a file that was cut off would otherwise look like a success.
fn is_complete_jpeg(bytes: &[u8]) -> bool {
    let mut at = 2;
    while let Some(&[first, marker]) = bytes.get(at..at + 2) {
        match (first, marker) {
            (0xff, 0xd9) => return true,
            // Fill bytes, and the escapes and restarts inside picture data.
            (0xff, 0xff) => at += 1,
            (0xff, 0x00 | 0x01 | 0xd0..=0xd7) => at += 2,
            (0xff, _) => match bytes.get(at + 2..at + 4) {
                // Every other marker starts with its length, so a thumbnail's end is passed over.
                Some(length) => at += 2 + usize::from(u16::from_be_bytes([length[0], length[1]])).max(2),
                None => return false,
            },
            _ => at += 1,
        }
    }
    false
}

/// Reads an image upright, with its colour profile and metadata.
fn decode(bytes: &[u8]) -> Result<Decoded> {
    // ISO base media files (HEIC, HEIF, AVIF) start with an `ftyp` box.
    if bytes.get(4..8) == Some(b"ftyp") {
        return decode_heif(bytes);
    }
    let reader = image::ImageReader::new(Cursor::new(bytes)).with_guessed_format().map_err(damaged)?;
    if reader.format() == Some(ImageFormat::Jpeg) && !is_complete_jpeg(bytes) {
        return Err(damaged("the file ends too early"));
    }
    let mut decoder = reader.into_decoder().map_err(damaged)?;
    let (width, height) = decoder.dimensions();
    check_size(width, height)?;
    let mut tags = Tags {
        icc: decoder.icc_profile().ok().flatten(),
        exif: decoder.exif_metadata().ok().flatten(),
        xmp: decoder.xmp_metadata().ok().flatten(),
    };
    let orientation = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    let mut image = DynamicImage::from_decoder(decoder).map_err(damaged)?;
    image.apply_orientation(orientation);
    upright(&mut tags);
    Ok(Decoded { pixels: image.into_rgba8(), tags })
}

fn decode_heif(bytes: &[u8]) -> Result<Decoded> {
    let info = heifer::read_info(bytes).map_err(damaged)?;
    check_size(info.width, info.height)?;
    let options = heifer::Options::new().with_max_pixels(MAX_PIXELS);
    let image = heifer::decode_with_options(bytes, &options).map_err(damaged)?;
    let meta = heifer::read_metadata(bytes).unwrap_or_default();
    let mut tags = Tags { icc: meta.icc_profile, exif: meta.exif, xmp: meta.xmp };
    upright(&mut tags);
    let pixels = RgbaImage::from_raw(image.width, image.height, image.to_rgba8())
        .ok_or_else(|| damaged("unexpected pixel count"))?;
    Ok(Decoded { pixels, tags })
}

/// The pixels are upright now, so no viewer may rotate them again.
fn upright(tags: &mut Tags) {
    if let Some(exif) = &mut tags.exif {
        let _ = Orientation::remove_from_exif_chunk(exif);
    }
}

fn animation(bytes: &[u8]) -> Result<Option<Animation>> {
    fn collect<'a>(decoder: impl AnimationDecoder<'a> + ImageDecoder) -> Result<Option<Animation>> {
        let (width, height) = decoder.dimensions();
        check_size(width, height)?;
        let loops = match decoder.loop_count() {
            LoopCount::Infinite => 0,
            LoopCount::Finite(n) => n.get(),
        };
        let mut frames = Vec::new();
        for frame in decoder.into_frames() {
            let frame = frame.map_err(damaged)?;
            let (numerator, denominator) = frame.delay().numer_denom_ms();
            frames.push((frame.into_buffer(), numerator / denominator.max(1)));
            check_size(width, height.saturating_mul(frames.len() as u32))?;
        }
        Ok((frames.len() > 1).then_some(Animation { frames, loops }))
    }
    match image::guess_format(bytes) {
        Ok(ImageFormat::Gif) => collect(GifDecoder::new(Cursor::new(bytes)).map_err(damaged)?),
        Ok(ImageFormat::WebP) => {
            let decoder = WebPDecoder::new(Cursor::new(bytes)).map_err(damaged)?;
            if decoder.has_animation() { collect(decoder) } else { Ok(None) }
        }
        _ => Ok(None),
    }
}

fn is_opaque(image: &RgbaImage) -> bool {
    image.as_raw().chunks(4096).all(|run| run.as_chunks::<4>().0.iter().fold(255, |all, p| all & p[3]) == 255)
}

fn resize(image: &RgbaImage, width: u32, height: u32) -> RgbaImage {
    // Both views have the length their size asks for, so neither call can fail.
    let source = fir::ImageRef::new(image.width(), image.height(), image.as_raw(), PixelType::U8x4)
        .expect("RGBA buffer matches its size");
    let mut target = fir::Image::new(width, height, PixelType::U8x4);
    let options = ResizeOptions::new().resize_alg(ResizeAlg::Convolution(FilterType::Lanczos3));
    Resizer::new().resize(&source, &mut target, &options).expect("same pixel type");
    RgbaImage::from_raw(width, height, target.into_vec()).expect("RGBA buffer matches its size")
}

/// Scales so that the longest side is at most `side`.
fn fit_within(image: &RgbaImage, side: u32) -> Option<RgbaImage> {
    let longest = image.width().max(image.height());
    (longest > side).then(|| {
        let scale = |n: u32| ((f64::from(n) * f64::from(side) / f64::from(longest)).round() as u32).max(1);
        resize(image, scale(image.width()), scale(image.height()))
    })
}

fn to_srgb(image: &mut RgbaImage, icc: &[u8]) -> std::result::Result<(), moxcms::CmsError> {
    let source = moxcms::ColorProfile::new_from_slice(icc)?;
    let transform = source.create_transform_8bit(
        moxcms::Layout::Rgba,
        &moxcms::ColorProfile::new_srgb(),
        moxcms::Layout::Rgba,
        moxcms::TransformOptions::default(),
    )?;
    let row = image.width() as usize * 4;
    let mut out = vec![0; row];
    for line in image.chunks_exact_mut(row) {
        transform.transform(line, &mut out)?;
        line.copy_from_slice(&out);
    }
    Ok(())
}

struct Prepared {
    pixels: RgbaImage,
    opaque: bool,
    tags: Tags,
    notes: Vec<String>,
}

/// Colour, size and metadata: everything before encoding.
fn prepare(decoded: Decoded, s: &Images) -> Prepared {
    let Decoded { mut pixels, mut tags } = decoded;
    let mut notes = Vec::new();
    // An unreadable profile is kept as it is.
    if s.color == Color::Srgb && tags.icc.as_deref().is_some_and(|icc| to_srgb(&mut pixels, icc).is_ok()) {
        tags.icc = None;
        notes.push("converted to sRGB".into());
    }
    if s.max_dimension > 0
        && let Some(smaller) = fit_within(&pixels, s.max_dimension)
    {
        notes.push(format!("resized to {}×{}", smaller.width(), smaller.height()));
        pixels = smaller;
    }
    match s.metadata {
        Metadata::Keep => {}
        Metadata::NoLocation => {
            tags.xmp = None; // it can also hold the location
            // If the location can't be removed cleanly, none of the details are kept.
            tags.exif = tags.exif.and_then(|exif| heifer::strip_exif_gps(&exif).ok());
        }
        Metadata::Strip => (tags.exif, tags.xmp) = (None, None),
    }
    Prepared { opaque: is_opaque(&pixels), pixels, tags, notes }
}

/// Composes onto white, for formats without transparency.
fn flatten(image: &RgbaImage) -> Vec<u8> {
    image
        .pixels()
        .flat_map(|p| {
            let alpha = u32::from(p[3]);
            [p[0], p[1], p[2]].map(|c| ((u32::from(c) * alpha + 255 * (255 - alpha) + 127) / 255) as u8)
        })
        .collect()
}

fn webp_lossy(quality: u32, effort: Effort) -> webp_turbo::Lossy {
    webp_turbo::Lossy::new(quality as f32).with_method(if effort == Effort::Fast { 4 } else { 6 })
}

fn avif_options(quality: u32, effort: Effort) -> heifer::EncodeOptions {
    let speed = match effort {
        Effort::Fast => heifer::EncodeSpeed::Fast,
        Effort::Balanced => heifer::EncodeSpeed::Medium,
        Effort::Best => heifer::EncodeSpeed::Slow,
    };
    heifer::EncodeOptions::new().with_codec(heifer::EncodeCodec::Av1).with_quality(quality as u8).with_speed(speed)
}

fn heifer_image(image: &RgbaImage, opaque: bool) -> heifer::Image {
    let mut out = heifer::Image::filled(image.width(), image.height(), 8, [0, 0, 0, 255]);
    for (to, from) in out.data.iter_mut().zip(image.as_raw()) {
        *to = u16::from(*from);
    }
    out.has_alpha = !opaque;
    out
}

fn encode(
    image: &RgbaImage,
    codec: Codec,
    quality: u32,
    s: &Images,
    opaque: bool,
    tags: &Tags,
    lossless: bool,
) -> Result<Vec<u8>> {
    let fitted = fit_within(image, codec.max_side());
    let image = fitted.as_ref().unwrap_or(image);
    let (width, height) = image.dimensions();
    let failed = |e: Box<dyn std::error::Error + Send + Sync>| ImageError::Encode(codec.label(), e);
    match codec {
        Codec::Webp => {
            let mut options = if lossless {
                webp_turbo::EncodeOptions::new(webp_turbo::Lossless::new().with_method(6).with_effort(80.0))
            } else {
                webp_turbo::EncodeOptions::new(webp_lossy(quality, s.effort))
            };
            if let Some(icc) = &tags.icc {
                options = options.with_icc_profile(icc);
            }
            if let Some(exif) = &tags.exif {
                options = options.with_exif(exif);
            }
            if let Some(xmp) = &tags.xmp {
                options = options.with_xmp(xmp);
            }
            webp_turbo::encode_rgba8(image.as_raw(), width, height, &options).map_err(|e| failed(e.into()))
        }
        Codec::Avif => {
            let mut meta = heifer::Metadata::new();
            meta.icc_profile = tags.icc.clone();
            meta.exif = tags.exif.clone();
            meta.xmp = tags.xmp.clone();
            heifer::encode_with_metadata(&heifer_image(image, opaque), &meta, &avif_options(quality, s.effort))
                .map_err(|e| failed(e.into()))
        }
        Codec::Jpeg => {
            use mozjpeg_rs::{Encoder, Preset, Subsampling};
            let preset = if s.jpeg_progressive { Preset::ProgressiveBalanced } else { Preset::BaselineBalanced };
            // Full colour detail at high quality keeps red and blue edges crisp.
            let subsampling = if quality >= 90 { Subsampling::S444 } else { Subsampling::S420 };
            let encoder = Encoder::new(preset)
                .quality(quality as u8)
                .subsampling(subsampling)
                .icc_profile(tags.icc.clone().unwrap_or_default())
                .exif_data(tags.exif.clone().unwrap_or_default())
                // A JPEG segment holds 64 KB; larger XMP doesn't fit.
                .xmp_data(tags.xmp.clone().filter(|x| x.len() < 65_000).unwrap_or_default());
            encoder.encode_rgb(&flatten(image), width, height).map_err(|e| failed(e.into()))
        }
    }
}

struct Encoded {
    codec: Codec,
    data: Vec<u8>,
    quality: u32,
    /// The scaled image, when it had to shrink to fit the target size.
    shrunk: Option<RgbaImage>,
    reached: bool,
}

/// The highest quality that fits in `target` bytes. Shrinks the image if even the lowest
/// acceptable quality is too big.
fn fit_to_size(p: &Prepared, codec: Codec, s: &Images, target: usize) -> Result<Encoded> {
    let max = codec.quality(s);
    let try_encode = |image: &RgbaImage, q| encode(image, codec, q, s, p.opaque, &p.tags, false);
    let data = try_encode(&p.pixels, max)?;
    let mut smallest = Encoded { codec, reached: data.len() <= target, data, quality: max, shrunk: None };
    let mut shrunk: Option<RgbaImage> = None;
    for _ in 0..6 {
        if smallest.reached {
            break;
        }
        let image = shrunk.as_ref().unwrap_or(&p.pixels);
        let (mut low, mut high) = (MIN_TARGET_QUALITY, max);
        let mut best = None;
        while low <= high {
            let quality = (low + high) / 2;
            let data = try_encode(image, quality)?;
            if data.len() <= target {
                best = Some((data, quality));
                low = quality + 1;
            } else {
                high = quality - 1;
                if data.len() < smallest.data.len() {
                    smallest = Encoded { codec, data, quality, shrunk: shrunk.clone(), reached: false };
                }
            }
        }
        if let Some((data, quality)) = best {
            return Ok(Encoded { codec, data, quality, shrunk, reached: true });
        }
        let (width, height) = image.dimensions();
        if width.min(height) < 64 {
            break;
        }
        // File size grows roughly with the number of pixels.
        let ratio = ((target as f64 / smallest.data.len() as f64).sqrt() * 0.95).max(0.5);
        let scale = |n: u32| ((f64::from(n) * ratio).round() as u32).max(1);
        shrunk = Some(resize(image, scale(width), scale(height)));
    }
    Ok(smallest)
}

fn encode_one(p: &Prepared, codec: Codec, s: &Images, lossless: bool) -> Result<Encoded> {
    if s.target_size_kb > 0 && !lossless {
        return fit_to_size(p, codec, s, s.target_size_kb as usize * 1024);
    }
    let quality = codec.quality(s);
    let data = encode(&p.pixels, codec, quality, s, p.opaque, &p.tags, lossless)?;
    Ok(Encoded { codec, data, quality, shrunk: None, reached: true })
}

fn candidates(format: Format, opaque: bool) -> &'static [Codec] {
    match format {
        Format::Webp => &[Codec::Webp],
        Format::Avif => &[Codec::Avif],
        Format::Jpeg => &[Codec::Jpeg],
        Format::Auto if opaque => &Codec::ALL,
        Format::Auto => &[Codec::Webp, Codec::Avif],
    }
}

/// Converts one image. `extension` is the source's, without the dot.
pub fn convert(bytes: &[u8], extension: &str, s: &Images) -> Result<Converted> {
    let extension = extension.to_ascii_lowercase();
    if let Some(animation) = animation(bytes)? {
        return convert_animation(&animation, s);
    }
    let mut p = prepare(decode(bytes)?, s);
    let mut notes = std::mem::take(&mut p.notes);

    let mut results = Vec::new();
    for &codec in candidates(s.format, p.opaque) {
        let lossless = s.png_lossless && codec == Codec::Webp && extension == "png";
        let result = encode_one(&p, codec, s, lossless)?;
        if lossless {
            notes.push("lossless".into());
        }
        if !result.reached {
            notes.push(format!("couldn't reach {} KB", s.target_size_kb));
        } else if let Some(image) = &result.shrunk {
            let (w, h) = image.dimensions();
            notes.push(format!("shrunk to {w}×{h} to fit {} KB", s.target_size_kb));
        }
        results.push(result);
    }
    results.sort_by_key(|r| r.data.len());
    if results.len() > 1 {
        let ranking: Vec<_> =
            results.iter().map(|r| format!("{} {}", r.codec.label(), human_size(r.data.len() as u64))).collect();
        notes.insert(0, format!("Auto: {}", ranking.join(" < ")));
    }
    if s.format == Format::Jpeg && !p.opaque {
        notes.push("transparency flattened onto white".into());
    }
    let Encoded { codec, data, quality, shrunk, .. } = results.swap_remove(0);

    if s.skip_if_larger && WEB_NATIVE.contains(&extension.as_str()) && data.len() >= bytes.len() {
        return Err(ImageError::Skip(format!(
            "The original ({}) is already smaller than the {} result ({})",
            human_size(bytes.len() as u64),
            codec.label(),
            human_size(data.len() as u64),
        )));
    }

    let image = shrunk.as_ref().unwrap_or(&p.pixels);
    let (width, height) = image.dimensions();
    let ext = codec.extension();
    let mut outputs = vec![Output { data, suffix: ext.into(), label: codec.label().into() }];
    for &w in s.responsive_widths.iter().filter(|w| **w < width) {
        let h = ((f64::from(height) * f64::from(w) / f64::from(width)).round() as u32).max(1);
        let data = encode(&resize(image, w, h), codec, quality, s, p.opaque, &p.tags, false)?;
        outputs.push(Output { data, suffix: format!("-{w}w{ext}"), label: format!("{w}w") });
    }
    if s.jpeg_fallback && codec != Codec::Jpeg {
        let data = encode(image, Codec::Jpeg, s.jpeg_quality, s, p.opaque, &p.tags, false)?;
        outputs.push(Output { data, suffix: ".jpg".into(), label: "JPEG fallback".into() });
    }
    Ok(Converted { outputs, note: notes.join(", "), width, height })
}

fn convert_animation(animation: &Animation, s: &Images) -> Result<Converted> {
    let codec = if s.format == Format::Avif { Codec::Avif } else { Codec::Webp };
    let failed = |e: Box<dyn std::error::Error + Send + Sync>| ImageError::Encode(codec.label(), e);
    let (width, height) = animation.frames[0].0.dimensions();
    let data = if codec == Codec::Avif {
        let frames: Vec<_> = animation.frames.iter().map(|(f, _)| heifer_image(f, is_opaque(f))).collect();
        let seconds: Vec<_> = animation.frames.iter().map(|(_, ms)| f64::from((*ms).max(1)) / 1000.0).collect();
        heifer::encode_sequence(&frames, &seconds, &avif_options(s.avif_quality, s.effort))
            .map_err(|e| failed(e.into()))?
    } else {
        use webp_turbo::{AnimationEncoder, AnimationOptions, LoopCount, PixelFormat, Pixels};
        let loops = u16::try_from(animation.loops).ok().and_then(std::num::NonZeroU16::new);
        let options = AnimationOptions::new().with_loop_count(loops.map_or(LoopCount::Forever, LoopCount::Times));
        let mut encoder = AnimationEncoder::new(width, height, &options).map_err(|e| failed(e.into()))?;
        let mut time = 0;
        for (frame, ms) in &animation.frames {
            let pixels = Pixels::new(frame.as_raw(), width, height, PixelFormat::Rgba8);
            encoder.add_frame(pixels, time, webp_lossy(s.webp_quality, s.effort)).map_err(|e| failed(e.into()))?;
            time += u64::from((*ms).max(1));
        }
        encoder.finish(Some(time)).map_err(|e| failed(e.into()))?
    };
    let note = match s.format {
        Format::Webp | Format::Avif => "animated".to_owned(),
        Format::Jpeg => "animated (kept as WebP - JPEG can't animate)".to_owned(),
        Format::Auto => "animated (kept as WebP)".to_owned(),
    };
    let outputs = vec![Output { data, suffix: codec.extension().into(), label: codec.label().into() }];
    Ok(Converted { outputs, note, width, height })
}
