import PhotosUI
import SwiftUI

struct SavedFile {
    let url: URL
    let size: Int
}

@MainActor @Observable
final class Item: Identifiable {
    enum State {
        case waiting, converting
        case done(before: Int, files: [SavedFile])
        case failed(String)
    }

    var name: String
    var state = State.waiting

    init(name: String) { self.name = name }
}

/// Converts files one after the other and saves the results in the app's folder in Files.
@MainActor @Observable
final class Work {
    private static let key = "options"

    private(set) var items: [Item] = []
    var options: Options {
        didSet { UserDefaults.standard.set(try? JSONEncoder().encode(options), forKey: Self.key) }
    }
    /// Photos are large; several at once could use up the memory iOS allows.
    private var last: Task<Void, Never>?

    init() {
        let saved = UserDefaults.standard.data(forKey: Self.key)
        options = saved.flatMap { try? JSONDecoder().decode(Options.self, from: $0) } ?? Options()
    }

    func add(files: [URL]) {
        for file in files {
            add(name: file.lastPathComponent) {
                let allowed = file.startAccessingSecurityScopedResource()
                defer { if allowed { file.stopAccessingSecurityScopedResource() } }
                return (file.lastPathComponent, try Data(contentsOf: file))
            }
        }
    }

    func add(photos: [PhotosPickerItem]) {
        for (index, photo) in photos.enumerated() {
            add(name: "Photo \(index + 1)") {
                guard let file = try await photo.loadTransferable(type: PhotoFile.self) else {
                    throw ConversionError(errorDescription: "The photo couldn't be loaded")
                }
                defer { try? FileManager.default.removeItem(at: file.url.deletingLastPathComponent()) }
                return (file.url.lastPathComponent, try Data(contentsOf: file.url))
            }
        }
    }

    private func add(name: String, load: @escaping @Sendable () async throws -> (String, Data)) {
        let item = Item(name: name)
        items.insert(item, at: 0)
        let (options, previous) = (options, last)
        last = Task {
            await previous?.value
            item.state = .converting
            do {
                let (name, before, files) = try await Task.detached(priority: .userInitiated) {
                    let (name, data) = try await load()
                    let made = try Converter.convert(name: name, data: data, options: options)
                    return (name, data.count, try made.map(Self.save))
                }.value
                item.name = name
                item.state = .done(before: before, files: files)
            } catch {
                item.state = .failed(error.localizedDescription)
            }
        }
    }

    /// Saves under a name nobody uses yet: `a.webp`, then `a-1.webp`.
    private nonisolated static func save(_ file: FinishedFile) throws -> SavedFile {
        let folder = URL.documentsDirectory
        let ending = (file.name as NSString).pathExtension
        let stem = (file.name as NSString).deletingPathExtension
        var url = folder.appending(path: file.name)
        var number = 0
        while FileManager.default.fileExists(atPath: url.path) {
            number += 1
            url = folder.appending(path: "\(stem)-\(number).\(ending)")
        }
        try file.data.write(to: url, options: .atomic)
        return SavedFile(url: url, size: file.data.count)
    }
}

/// A photo in its original format, with its own name.
private struct PhotoFile: Transferable {
    let url: URL

    static var transferRepresentation: some TransferRepresentation {
        FileRepresentation(importedContentType: .image) { received in
            // The received file is gone once this returns.
            let folder = URL.temporaryDirectory.appending(path: UUID().uuidString)
            try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
            let copy = folder.appending(path: received.file.lastPathComponent)
            try FileManager.default.copyItem(at: received.file, to: copy)
            return PhotoFile(url: copy)
        }
    }
}
