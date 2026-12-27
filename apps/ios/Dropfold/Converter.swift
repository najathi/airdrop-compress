import Foundation

struct FinishedFile {
    let name: String
    let data: Data
}

struct ConversionError: LocalizedError {
    let errorDescription: String?
}

/// The Rust converter.
enum Converter {
    /// Converts one file. Slow: call it away from the main actor.
    static func convert(name: String, data: Data, options: Options) throws -> [FinishedFile] {
        let name = Array(name.utf8)
        let settings = Array(options.settings)
        let answer = data.withUnsafeBytes { data in
            dropfold_convert(name, name.count, data.bindMemory(to: UInt8.self).baseAddress, data.count,
                             settings, settings.count)
        }
        defer { dropfold_free(answer) }
        var rest = UnsafeBufferPointer(start: answer.data, count: answer.length)[...]
        func part() -> Data {
            let length = rest.prefix(4).reduce(0) { $0 << 8 | Int($1) }
            rest = rest.dropFirst(4)
            defer { rest = rest.dropFirst(length) }
            return Data(rest.prefix(length))
        }
        guard rest.popFirst() == 0 else {
            throw ConversionError(errorDescription: String(decoding: part(), as: UTF8.self))
        }
        var files: [FinishedFile] = []
        while !rest.isEmpty {
            let name = String(decoding: part(), as: UTF8.self)
            files.append(FinishedFile(name: name, data: part()))
        }
        return files
    }
}

/// What the user can choose, passed on under the same names as in the desktop app.
struct Options: Codable, Equatable {
    var format = "webp"
    var quality = ["webp": 80.0, "avif": 60, "jpeg": 82]
    var maxDimension = 0
    var targetSizeKB = 0
    var metadata = "keep"
    var webNames = false

    var settings: Data {
        var images: [String: Any] = [
            "format": format, "max_dimension": maxDimension, "target_size_kb": targetSizeKB,
            "metadata": metadata, "seo_filenames": webNames,
        ]
        for (format, value) in quality { images["\(format)_quality"] = Int(value) }
        // Only texts, numbers and booleans: this can't fail.
        return try! JSONSerialization.data(withJSONObject: ["images": images])
    }

    /// These options with what another device changed.
    func with(_ changes: [String: Any]) -> Options {
        guard let images = changes["images"] as? [String: Any] else { return self }
        var new = self
        new.format = images["format"] as? String ?? format
        for format in quality.keys {
            if let value = images["\(format)_quality"] as? Int { new.quality[format] = Double(value) }
        }
        new.maxDimension = images["max_dimension"] as? Int ?? maxDimension
        new.targetSizeKB = images["target_size_kb"] as? Int ?? targetSizeKB
        new.metadata = images["metadata"] as? String ?? metadata
        new.webNames = images["seo_filenames"] as? Bool ?? webNames
        return new
    }
}
