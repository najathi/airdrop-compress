//! The converters for the phone apps: one function, called over JNI on Android and as a C
//! function on iOS.
//!
//! The answer is one block of bytes: a status byte (0 or 1), then either an error text, or for
//! each finished file its name and data. Every part has its length in front, as a big-endian
//! `u32`.

use std::panic::{AssertUnwindSafe, catch_unwind};

use dropfold_core::convert::convert;
use dropfold_core::settings::Settings;

fn answer(name: &str, data: &[u8], settings: &str) -> Vec<u8> {
    let (settings, _) = Settings::load(settings);
    // A bug in a decoder must not take the app down with it.
    let result = catch_unwind(AssertUnwindSafe(|| convert(name, data, &settings)))
        .unwrap_or_else(|_| Err("The file is damaged and can't be converted".into()));
    let mut out = Vec::new();
    let mut part = |bytes: &[u8]| {
        // Files are far below 4 GB: they were in this phone's memory a moment ago.
        out.extend_from_slice(&u32::try_from(bytes.len()).unwrap_or(0).to_be_bytes());
        out.extend_from_slice(bytes);
    };
    let ok = match &result {
        Ok(files) => {
            for file in files {
                part(file.name.as_bytes());
                part(&file.data);
            }
            0
        }
        Err(message) => {
            part(message.as_bytes());
            1
        }
    };
    out.insert(0, ok);
    out
}

#[cfg(target_os = "android")]
mod android {
    use jni::JNIEnv;
    use jni::objects::{JByteArray, JClass, JString};
    use jni::sys::jbyteArray;

    /// `Converter.convert(name, data, settings)`. Null only if Java itself is out of memory.
    #[unsafe(no_mangle)]
    pub extern "system" fn Java_com_najathi_dropfold_Converter_convert(
        mut env: JNIEnv<'_>,
        _: JClass<'_>,
        name: JString<'_>,
        data: JByteArray<'_>,
        settings: JString<'_>,
    ) -> jbyteArray {
        let mut run = || -> jni::errors::Result<jbyteArray> {
            let name: String = env.get_string(&name)?.into();
            let settings: String = env.get_string(&settings)?.into();
            let data = env.convert_byte_array(&data)?;
            Ok(env.byte_array_from_slice(&super::answer(&name, &data, &settings))?.into_raw())
        };
        run().unwrap_or(std::ptr::null_mut())
    }
}

#[cfg(not(target_os = "android"))]
mod c {
    use std::slice;

    /// Bytes owned by Rust; give them back with `dropfold_free`.
    #[repr(C)]
    pub struct Bytes {
        data: *mut u8,
        length: usize,
    }

    /// # Safety
    /// Each pointer must be valid for reading the length that follows it.
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn dropfold_convert(
        name: *const u8,
        name_length: usize,
        data: *const u8,
        data_length: usize,
        settings: *const u8,
        settings_length: usize,
    ) -> Bytes {
        let read = |pointer: *const u8, length| match length {
            0 => &[][..],
            // SAFETY: the caller promises that the pointer is valid for this length.
            _ => unsafe { slice::from_raw_parts(pointer, length) },
        };
        let name = String::from_utf8_lossy(read(name, name_length));
        let settings = String::from_utf8_lossy(read(settings, settings_length));
        let answer = super::answer(&name, read(data, data_length), &settings).into_boxed_slice();
        let length = answer.len();
        Bytes { data: Box::into_raw(answer).cast(), length }
    }

    /// # Safety
    /// `bytes` must come from `dropfold_convert` and be freed only once.
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn dropfold_free(bytes: Bytes) {
        // SAFETY: this rebuilds exactly the box that `dropfold_convert` took apart.
        drop(unsafe { Box::from_raw(std::ptr::slice_from_raw_parts_mut(bytes.data, bytes.length)) });
    }
}

#[cfg(test)]
mod tests {
    use super::answer;

    #[test]
    fn answers_can_be_told_apart() {
        assert_eq!(answer("a.txt", b"hi", "{}"), b"\0\0\0\0\x04a.md\0\0\0\x03hi\n");
        let error = answer("a.mov", b"hi", "{}");
        assert_eq!(error[0], 1);
        assert_eq!(&error[5..], b"No converter for .mov files");
    }
}
