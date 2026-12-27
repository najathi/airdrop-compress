import SwiftUI

/// What the devices screen shows, as the Rust part reports it.
struct DeviceStatus: Decodable {
    struct Pairing: Decodable {
        enum Step: String, Decodable { case closed, open, calling, asking }
        let `is`: Step
        /// Only while asking.
        let name: String?
        let code: String?
        let answered: Bool?
    }

    struct Nearby: Decodable, Identifiable {
        let id: String
        let name: String
    }

    struct Device: Decodable, Identifiable {
        enum Presence: String, Decodable { case syncing, nearby, away }
        let key: String
        let name: String
        let presence: Presence
        let waiting: Int
        let problem: String?
        var id: String { key }
    }

    struct Advert: Decodable, Equatable {
        let id: String
        let port: UInt16
        let name: String?
    }

    /// A file from another device that isn't in the app's folder yet.
    struct Arrival: Decodable {
        let id: String
        let name: String
        let path: String
        let from: String
    }

    let revision: UInt64
    let name: String
    let pairing: Pairing
    let nearby: [Nearby]
    let devices: [Device]
    let shareFiles: Bool
    let shareSettings: Bool
    let notice: String?
    let advert: Advert?
    let address: String?
    /// Only in answers to `wait`.
    let received: [Arrival]?
}

/// The Rust part that talks to other devices: commands and answers as JSON.
private enum Sync {
    /// One at a time and in order, so that a stop never overtakes a start.
    static let commands = DispatchQueue(label: "devices.commands", qos: .userInitiated)
    /// `wait` blocks for a long time and needs a thread of its own.
    static let news = DispatchQueue(label: "devices.news", qos: .utility)

    static func ask(_ command: Data, on queue: DispatchQueue) async throws -> Data {
        let answer = await withCheckedContinuation { done in
            queue.async {
                let bytes = command.withUnsafeBytes {
                    dropfold_sync($0.bindMemory(to: UInt8.self).baseAddress, command.count)
                }
                defer { dropfold_free(bytes) }
                done.resume(returning: Data(bytes: bytes.data, count: bytes.length))
            }
        }
        struct Failure: Decodable { let error: String }
        if let failure = try? JSONDecoder().decode(Failure.self, from: answer) {
            throw ConversionError(errorDescription: failure.error)
        }
        return answer
    }
}

/// Shares results and options with the person's other devices, while the app is open.
@MainActor @Observable
final class Devices {
    private(set) var status: DeviceStatus?
    /// Why the last action didn't work.
    private(set) var problem: String?

    @ObservationIgnored private var bonjour: Bonjour?
    @ObservationIgnored private var following: Task<Void, Never>?
    @ObservationIgnored private var sending: Task<Void, Never>?

    /// Connects while the app is in front. `receive` saves a file, `adopt` takes over options.
    func open(options: Options, receive: @escaping (DeviceStatus.Arrival) throws -> Void, adopt: @escaping ([String: Any]) -> Void) {
        guard following == nil else { return run("start") }
        bonjour = Bonjour { [weak self] id, name, addresses in
            self?.run("found", ["id": id, "name": name ?? NSNull(), "addresses": addresses])
        } lost: { [weak self] id in
            self?.run("lost", ["id": id])
        }
        following = Task {
            do {
                var folder = URL.applicationSupportDirectory.appending(path: "sync")
                try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
                // A copy of it on another device would pretend to be this one.
                var values = URLResourceValues()
                values.isExcludedFromBackup = true
                try folder.setResourceValues(values)
                let settings = try JSONSerialization.jsonObject(with: options.settings)
                publish(try await ask("open", [
                    "folder": folder.path, "name": UIDevice.current.name, "settings": settings,
                    "changed": options != Options(),
                ]))
                publish(try await ask("start"))
                while !Task.isCancelled {
                    let answer = try await ask("wait", ["revision": status?.revision ?? 0], on: Sync.news)
                    if let changes = (try JSONSerialization.jsonObject(with: answer) as? [String: Any])?["settings"] as? [String: Any] {
                        adopt(changes)
                    }
                    publish(answer)
                    for file in status?.received ?? [] {
                        // One that can't be saved now is tried again later.
                        guard (try? receive(file)) != nil else { continue }
                        _ = try await ask("taken", ["id": file.id])
                    }
                }
            } catch {
                problem = error.localizedDescription
            }
        }
    }

    func close() {
        bonjour?.follow(nil)
        run("stop")
    }

    private func ask(_ what: String, _ values: [String: Any] = [:], on queue: DispatchQueue = Sync.commands) async throws -> Data {
        let command = try JSONSerialization.data(withJSONObject: values.merging(["do": what]) { $1 })
        return try await Sync.ask(command, on: queue)
    }

    private func publish(_ answer: Data) {
        let decoder = JSONDecoder()
        decoder.keyDecodingStrategy = .convertFromSnakeCase
        do {
            let new = try decoder.decode(DeviceStatus.self, from: answer)
            status = new
            bonjour?.follow(new.advert)
        } catch {
            problem = error.localizedDescription
        }
    }

    func run(_ what: String, _ values: [String: Any] = [:]) {
        problem = nil
        Task {
            do { _ = try await ask(what, values) } catch { problem = error.localizedDescription }
        }
    }

    /// Sends a finished file to the other devices, now or when they are nearby.
    func share(_ file: SavedFile) {
        guard status?.devices.isEmpty == false else { return }
        run("share", ["path": file.url.path, "name": file.url.lastPathComponent])
    }

    /// Sends the options once they stay the same for a moment: a slider changes them all the time.
    func share(_ options: Options) {
        sending?.cancel()
        sending = Task {
            guard (try? await Task.sleep(for: .milliseconds(600))) != nil,
                  let values = try? JSONSerialization.jsonObject(with: options.settings) else { return }
            run("settings", ["values": values])
        }
    }
}
