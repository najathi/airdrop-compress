import Foundation

/// Finds other devices on the network and announces this one. iOS lets apps do this only through
/// its own service, so the Rust part gets the results from here.
@MainActor
final class Bonjour: NSObject, @preconcurrency NetServiceDelegate, @preconcurrency NetServiceBrowserDelegate {
    private static let type = "_dropfold._tcp."
    private static let domain = "local."

    private let found: (_ id: String, _ name: String?, _ addresses: [String]) -> Void
    private let lost: (_ id: String) -> Void
    private var browser: NetServiceBrowser?
    private var others: [String: NetService] = [:]
    private var own: NetService?
    private var advert: DeviceStatus.Advert?

    init(found: @escaping (String, String?, [String]) -> Void, lost: @escaping (String) -> Void) {
        (self.found, self.lost) = (found, lost)
    }

    /// Announces what the Rust part wants to, and looks for others as long as it does.
    func follow(_ new: DeviceStatus.Advert?) {
        guard new != advert else { return }
        defer { advert = new }
        guard let new else { return stop() }
        if own == nil || advert?.port != new.port {
            own?.stop()
            let service = NetService(domain: Self.domain, type: Self.type, name: new.id, port: Int32(new.port))
            service.setTXTRecord(text(new))
            service.publish(options: .noAutoRename)
            own = service
        } else {
            own?.setTXTRecord(text(new))
        }
        if browser == nil {
            let browser = NetServiceBrowser()
            browser.delegate = self
            browser.searchForServices(ofType: Self.type, inDomain: Self.domain)
            self.browser = browser
        }
    }

    private func text(_ advert: DeviceStatus.Advert) -> Data {
        NetService.data(fromTXTRecord: advert.name.map { ["name": Data($0.utf8)] } ?? [:])
    }

    private func stop() {
        own?.stop()
        browser?.stop()
        others.values.forEach { $0.stop() }
        (own, browser, others) = (nil, nil, [:])
    }

    func netServiceBrowser(_: NetServiceBrowser, didFind service: NetService, moreComing: Bool) {
        others[service.name] = service
        service.delegate = self
        service.resolve(withTimeout: 10)
        // The name appears in the text only while the other device is being added.
        service.startMonitoring()
    }

    func netServiceBrowser(_: NetServiceBrowser, didRemove service: NetService, moreComing: Bool) {
        others.removeValue(forKey: service.name)?.stop()
        lost(service.name)
    }

    func netServiceDidResolveAddress(_ service: NetService) {
        report(service, text: service.txtRecordData())
    }

    func netService(_ service: NetService, didUpdateTXTRecord data: Data) {
        report(service, text: data)
    }

    private func report(_ service: NetService, text: Data?) {
        let addresses = (service.addresses ?? []).compactMap(Self.address)
        guard !addresses.isEmpty else { return }
        let name = text.flatMap { NetService.dictionary(fromTXTRecord: $0)["name"] }
        found(service.name, name.map { String(decoding: $0, as: UTF8.self) }, addresses)
    }

    /// `192.168.1.20:47653`; nil for IPv6, which the Rust part doesn't use.
    private static func address(_ data: Data) -> String? {
        data.withUnsafeBytes { raw in
            guard raw.count >= MemoryLayout<sockaddr_in>.size else { return nil }
            var address = raw.loadUnaligned(as: sockaddr_in.self)
            guard address.sin_family == sa_family_t(AF_INET) else { return nil }
            var text = [CChar](repeating: 0, count: Int(INET_ADDRSTRLEN))
            guard inet_ntop(AF_INET, &address.sin_addr, &text, socklen_t(text.count)) != nil else { return nil }
            let ip = String(decoding: text.prefix { $0 != 0 }.map(UInt8.init(bitPattern:)), as: UTF8.self)
            return "\(ip):\(UInt16(bigEndian: address.sin_port))"
        }
    }
}
