import SwiftUI

struct DevicesView: View {
    let devices: Devices
    @State private var address = ""
    @State private var removing: DeviceStatus.Device?
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            Form {
                if let status = devices.status {
                    switch status.pairing.is {
                    case .closed: start
                    case .open: looking(status)
                    case .calling: Section { ProgressView("Connecting…") }
                    case .asking: compare(status.pairing)
                    }
                    if let notice = status.notice { Section { Text(notice) } }
                    if !status.devices.isEmpty { paired(status) }
                }
                if let problem = devices.problem { Section { Text(problem).foregroundStyle(.red) } }
            }
            .navigationTitle("Devices")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { Button("Done") { dismiss() } }
        }
        .onDisappear { devices.run("close_pairing") }
        .confirmationDialog(
            "Remove \(removing?.name ?? "")?", isPresented: Binding { removing != nil } set: { if !$0 { removing = nil } },
            titleVisibility: .visible, presenting: removing
        ) { device in
            Button("Remove", role: .destructive) { devices.run("remove", ["key": device.key]) }
        } message: { _ in
            Text("It no longer sends files here or gets any. Files that were shared stay on both devices.")
        }
    }

    private var start: some View {
        Section {
            Button("Add a device") { devices.run("open_pairing") }
        } footer: {
            Text("""
                What one of your devices converts appears on the others. Files go directly from device to device, \
                encrypted, on your own network, while Dropfold is open here.
                """)
        }
    }

    @ViewBuilder private func looking(_ status: DeviceStatus) -> some View {
        Section {
            HStack {
                Text("Looking for devices…")
                Spacer()
                ProgressView()
            }
            ForEach(status.nearby) { other in
                LabeledContent(other.name) { Button("Pair") { devices.run("pair", ["id": other.id]) } }
            }
            Button("Cancel", role: .cancel) { devices.run("close_pairing") }
        } footer: {
            Text("On the other device, open Devices in Dropfold and choose Add a device. This one is called \(status.name).")
        }
        Section {
            TextField("As shown on the other device", text: $address)
                .keyboardType(.numbersAndPunctuation)
                .autocorrectionDisabled()
                .textInputAutocapitalization(.never)
            Button("Connect") { devices.run("pair_address", ["address": address]) }.disabled(address.isEmpty)
        } header: {
            Text("Not listed? Enter its address")
        } footer: {
            if let own = status.address { Text("This device’s address is \(own).") }
        }
    }

    private func compare(_ pairing: DeviceStatus.Pairing) -> some View {
        Section {
            Text(pairing.code ?? "").font(.system(size: 44, weight: .semibold).monospacedDigit()).frame(maxWidth: .infinity)
            if pairing.answered != true {
                Button("Yes, pair") { devices.run("answer", ["same": true]) }
                Button("No", role: .destructive) { devices.run("answer", ["same": false]) }
            }
        } header: {
            let name = pairing.name ?? ""
            Text(pairing.answered == true ? "Waiting for \(name)…" : "Does \(name) show the same number?").textCase(nil)
        }
    }

    @ViewBuilder private func paired(_ status: DeviceStatus) -> some View {
        Section("Your devices") {
            ForEach(status.devices) { device in
                HStack {
                    VStack(alignment: .leading) {
                        Text(device.name)
                        Text(device.problem ?? state(device)).font(.subheadline).foregroundStyle(.secondary)
                    }
                    Spacer()
                    Button("Remove") { removing = device }.buttonStyle(.borderless)
                }
            }
        }
        Section {
            Toggle("Share new results", isOn: Binding { status.shareFiles } set: {
                devices.run("sharing", ["files": $0, "settings": status.shareSettings])
            })
            Toggle("Same options everywhere", isOn: Binding { status.shareSettings } set: {
                devices.run("sharing", ["files": status.shareFiles, "settings": $0])
            })
        } footer: {
            Text("The latest change to the options wins.")
        }
    }

    private func state(_ device: DeviceStatus.Device) -> String {
        let files = device.waiting == 1 ? "1 file waiting" : "\(device.waiting) files waiting"
        switch device.presence {
        case .syncing: return "Syncing…"
        case .nearby: return device.waiting > 0 ? "Nearby, \(files)" : "Up to date"
        case .away: return device.waiting > 0 ? "Not here now, \(files)" : "Not here now"
        }
    }
}
