import PhotosUI
import SwiftUI

@main
struct DropfoldApp: App {
    @State private var work = Work()

    var body: some Scene {
        WindowGroup {
            ContentView(work: work)
                // “Open in Dropfold” from Files, Mail and other apps.
                .onOpenURL { work.add(files: [$0]) }
        }
    }
}

struct ContentView: View {
    @Bindable var work: Work
    @State private var photos: [PhotosPickerItem] = []
    @State private var choosingFiles = false
    @State private var showingOptions = false

    var body: some View {
        NavigationStack {
            List(work.items) { Entry(item: $0) }
                .listStyle(.plain)
                .overlay {
                    if work.items.isEmpty {
                        ContentUnavailableView {
                            Label("Smaller photos, readable documents", systemImage: "drop.fill")
                        } description: {
                            Text("Photos become WebP, AVIF or JPEG. Documents become Markdown. Nothing leaves this device.")
                        }
                    }
                }
                .navigationTitle("Dropfold")
                .toolbar { Button("Options", systemImage: "slider.horizontal.3") { showingOptions = true } }
                .safeAreaInset(edge: .bottom) {
                    HStack(spacing: 12) {
                        PhotosPicker(selection: $photos, matching: .images, preferredItemEncoding: .current) {
                            Text("Photos").frame(maxWidth: .infinity)
                        }
                        .buttonStyle(.borderedProminent)
                        Button { choosingFiles = true } label: { Text("Files").frame(maxWidth: .infinity) }
                            .buttonStyle(.bordered)
                    }
                    .controlSize(.large)
                    .padding()
                    .background(.bar)
                }
        }
        .onChange(of: photos) {
            guard !photos.isEmpty else { return }
            work.add(photos: photos)
            photos = []
        }
        .fileImporter(isPresented: $choosingFiles, allowedContentTypes: [.item], allowsMultipleSelection: true) {
            if case .success(let files) = $0 { work.add(files: files) }
        }
        .dropDestination(for: URL.self) { files, _ in
            work.add(files: files)
            return true
        }
        .sheet(isPresented: $showingOptions) { OptionsView(options: $work.options) }
    }
}

private struct Entry: View {
    let item: Item

    var body: some View {
        HStack {
            VStack(alignment: .leading, spacing: 4) {
                Text(item.name).lineLimit(1).truncationMode(.middle)
                Group {
                    switch item.state {
                    case .waiting: Text("Waiting")
                    case .converting: ProgressView()
                    case .failed(let reason): Text(reason).foregroundStyle(.red)
                    case .done(let before, let files): Text(summary(before, files))
                    }
                }
                .font(.subheadline)
                .foregroundStyle(.secondary)
            }
            Spacer()
            if case .done(_, let files) = item.state {
                ShareLink(items: files.map(\.url)) { Label("Share", systemImage: "square.and.arrow.up") }
                    .labelStyle(.iconOnly)
                    .buttonStyle(.borderless)
            }
        }
    }

    private func summary(_ before: Int, _ files: [SavedFile]) -> String {
        guard let first = files.first else { return "" }
        if first.url.pathExtension == "md" { return "Saved as \(first.url.lastPathComponent)" }
        let saved = Int((100 - Double(first.size) * 100 / Double(before)).rounded())
        let sizes = "\(before.formatted(.byteCount(style: .file))) to \(first.size.formatted(.byteCount(style: .file)))"
        return "\(sizes), \(abs(saved))% \(saved >= 0 ? "smaller" : "larger")"
    }
}

private struct OptionsView: View {
    @Binding var options: Options
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            Form {
                Section {
                    Picker("Format", selection: $options.format) {
                        Text("WebP").tag("webp")
                        Text("AVIF").tag("avif")
                        Text("JPEG").tag("jpeg")
                        Text("Smallest").tag("auto")
                    }
                    if let quality = options.quality[options.format] {
                        VStack {
                            LabeledContent("Quality", value: Int(quality).formatted())
                            Slider(value: Binding { quality } set: { options.quality[options.format] = $0.rounded() }, in: 1...100) {
                                Text("Quality")
                            }
                        }
                    }
                }
                Section {
                    Picker("Longest edge", selection: $options.maxDimension) {
                        Text("Original").tag(0)
                        ForEach([2560, 1920, 1280, 800], id: \.self) { Text(verbatim: "\($0) px").tag($0) }
                    }
                    Picker("Target size", selection: $options.targetSizeKB) {
                        Text("None").tag(0)
                        ForEach([100, 200, 500], id: \.self) { Text(verbatim: "\($0) KB").tag($0) }
                        Text("1 MB").tag(1000)
                    }
                    Picker("Photo details", selection: $options.metadata) {
                        Text("Keep").tag("keep")
                        Text("Remove location").tag("no_location")
                        Text("Remove all").tag("strip")
                    }
                    Toggle("Web-friendly names", isOn: $options.webNames)
                } footer: {
                    Text("Results are saved in the Dropfold folder in Files.")
                }
            }
            .navigationTitle("Options")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { Button("Done") { dismiss() } }
        }
    }
}
