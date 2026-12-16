import SwiftUI
import AppKit
import UniformTypeIdentifiers

private let lime = Color(red: 0.80, green: 0.97, blue: 0.35)
private let ink = Color(red: 0.045, green: 0.12, blue: 0.125)

/// Draw the mark directly so it also works outside an asset catalog.
struct TennisMark: View {
    let color: Color
    var body: some View {
        Canvas { context, size in
            let scale = min(size.width, size.height) / 632
            context.translateBy(x: size.width / 2, y: size.height / 2)
            context.scaleBy(x: scale, y: -scale)
            context.rotate(by: .radians(-0.55))
            let ball = Path(ellipseIn: CGRect(x: -316, y: -316, width: 632, height: 632))
            context.clip(to: ball)
            context.fill(ball, with: .color(color))
            context.blendMode = .destinationOut
            for x in [-768, 88] {
                let seam = Path(ellipseIn: CGRect(x: x, y: -340, width: 680, height: 680))
                context.stroke(seam, with: .color(.black), lineWidth: 42)
            }
        }
        .accessibilityHidden(true)
    }
}

struct ReleaseInfo: Decodable {
    let available: Bool
    let installable: Bool
    let version: String
    let notes: String
    let url: URL
}

@MainActor
final class UpdateModel: ObservableObject {
    @Published var automatic = UserDefaults.standard.bool(forKey: "automaticUpdates") {
        didSet { UserDefaults.standard.set(automatic, forKey: "automaticUpdates") }
    }
    @Published var beta = UserDefaults.standard.bool(forKey: "includePreviews") {
        didSet {
            UserDefaults.standard.set(beta, forKey: "includePreviews")
            release = nil
            message = ""
        }
    }
    @Published var release: ReleaseInfo?
    @Published var message = ""
    @Published var checking = false
    @Published var installing = false
    private var started = false

    func onLaunch() {
        guard !started else { return }
        started = true
        if automatic { check() }
    }
    func install() {
        guard let release, release.installable, !checking else { return }
        checking = true
        installing = true
        message = "Downloading and verifying update…"
        let args = ["--install-update", release.version] + (beta ? ["--beta"] : [])
        DispatchQueue.global(qos: .userInitiated).async {
            let process = Process()
            let input = Pipe(), output = Pipe(), errors = Pipe()
            process.executableURL = Bundle.main.bundleURL.appendingPathComponent("Contents/Helpers/rallycut")
            process.arguments = args
            process.standardOutput = output
            process.standardError = errors
            process.standardInput = input
            do {
                try process.run()
                let reply = output.fileHandleForReading.availableData
                if String(decoding: reply, as: UTF8.self).trimmingCharacters(in: .whitespacesAndNewlines) == "READY" {
                    try input.fileHandleForWriting.write(contentsOf: Data("INSTALL\n".utf8))
                    DispatchQueue.main.async { NSApp.terminate(nil) }
                    return
                }
                input.fileHandleForWriting.closeFile()
                let detail = String(decoding: errors.fileHandleForReading.readDataToEndOfFile(), as: UTF8.self)
                DispatchQueue.main.async {
                    self.message = detail.isEmpty ? "Installation failed. Use the GitHub download." : detail
                    self.installing = false
                    self.checking = false
                }
            } catch {
                DispatchQueue.main.async {
                    self.message = error.localizedDescription
                    self.installing = false
                    self.checking = false
                }
            }
        }
    }
    func check() {
        guard !checking else { return }
        checking = true
        release = nil
        message = "Checking GitHub…"
        let arguments = beta ? ["--check-updates", "--beta"] : ["--check-updates"]
        DispatchQueue.global(qos: .utility).async {
            let process = Process()
            process.executableURL = Bundle.main.bundleURL.appendingPathComponent("Contents/Helpers/rallycut")
            process.arguments = arguments
            let pipe = Pipe()
            process.standardOutput = pipe
            process.standardError = pipe
            do {
                try process.run()
                let data = pipe.fileHandleForReading.readDataToEndOfFile()
                process.waitUntilExit()
                guard process.terminationStatus == 0 else {
                    let error = String(decoding: data, as: UTF8.self).trimmingCharacters(in: .whitespacesAndNewlines)
                    DispatchQueue.main.async {
                        self.checking = false
                        self.message = error.isEmpty ? "Could not check for updates." : error
                    }
                    return
                }
                let info = try JSONDecoder().decode(ReleaseInfo.self, from: data)
                DispatchQueue.main.async {
                    self.checking = false
                    self.release = info
                    if info.version.isEmpty { self.message = "No compatible release on this channel." }
                    else { self.message = info.available ? "Version \(info.version) available" : "RallyCut is up to date." }
                }
            } catch {
                DispatchQueue.main.async {
                    self.checking = false
                    self.message = "Update check failed. Please try again."
                }
            }
        }
    }
}

@main
struct RallyCutApp: App {
    @StateObject private var updates = UpdateModel()
    @StateObject private var model = Model()
    @NSApplicationDelegateAdaptor(Delegate.self) var delegate
    var body: some Scene {
        Window("RallyCut", id: "main") {
            Dashboard().environmentObject(updates).environmentObject(model).onAppear { updates.onLaunch() }
        }
        .windowResizability(.contentSize)
        .windowStyle(.hiddenTitleBar)
        .commands { AboutCommands() }

        Window("About RallyCut", id: "about") {
            AboutView().environmentObject(updates).environmentObject(model)
        }
        .windowResizability(.contentSize)
    }
}

struct AboutCommands: Commands {
    @Environment(\.openWindow) private var openWindow
    var body: some Commands {
        CommandGroup(replacing: .appInfo) {
            Button("About RallyCut") { openWindow(id: "about") }
        }
    }
}

struct AboutView: View {
    @EnvironmentObject private var model: Model
    @EnvironmentObject private var updates: UpdateModel
    private let version = Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? ""
    private let repository = URL(string: "https://github.com/wahyubrr/rallycut")!

    var body: some View {
        VStack(spacing: 10) {
            TennisMark(color: lime)
                .frame(width: 66, height: 66)
                .frame(width: 92, height: 92)
                .background(ink, in: RoundedRectangle(cornerRadius: 21))
            Text("RallyCut").font(.system(size: 26, weight: .bold, design: .rounded))
            Text("Version \(version)").foregroundStyle(.secondary)
            Divider().padding(.vertical, 6)
            Text("Created by Wahyu Berlianto").font(.headline)
            Link("github.com/wahyubrr/rallycut", destination: repository)
            Divider().padding(.vertical, 5)
            Picker("Channel", selection: $updates.beta) {
                Text("Stable").tag(false)
                Text("Stable + beta").tag(true)
            }.pickerStyle(.segmented).disabled(updates.checking)
            Toggle("Check GitHub on startup", isOn: $updates.automatic)
            Button("Check for Updates") { updates.check() }.disabled(updates.checking)
            if !updates.message.isEmpty {
                Text(updates.message).multilineTextAlignment(.center).fixedSize(horizontal: false, vertical: true)
            }
            if let release = updates.release {
                if !release.notes.isEmpty {
                    ScrollView {
                        Text(verbatim: release.notes).frame(maxWidth: .infinity, alignment: .leading).textSelection(.enabled)
                    }.frame(height: 105)
                }
                if release.installable {
                    Button("Download, Install and Restart") { updates.install() }
                        .disabled(model.busy || updates.checking)
                    if model.busy { Text("Wait for processing to finish.").font(.caption) }
                }
                Link(release.available ? "Download on GitHub ↗" : "View releases on GitHub ↗", destination: release.url)
            }

        }
        .padding(28).frame(width: 350)
    }
}

class Delegate: NSObject, NSApplicationDelegate {
    func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool { true }
    func applicationDidFinishLaunching(_ notification: Notification) {
        NSApp.setActivationPolicy(.regular)
        NSApp.activate(ignoringOtherApps: true)
    }
}

enum Mode: String, CaseIterable {
    case combined = "Combined video", split = "Separate clips", report = "Timestamps only"
    var detail: String {
        switch self {
        case .combined: return "One highlight video per recording and a Markdown report."
        case .split: return "A folder of clips per recording and a Markdown report."
        case .report: return "A Markdown report with estimated start and end times."
        }
    }
}

@MainActor
final class Model: ObservableObject {
    @Published var sources: [URL] = []
    @Published var destination: URL?
    @Published var mode = Mode.combined
    @Published var fast = false
    @Published var precise = false
    @Published var threshold = 9.0
    @Published var court = ""
    @Published var hovering = false
    @Published var advanced = false
    @Published var busy = false
    @Published var exportPercent: Int?
    @Published var status = "Ready"
    @Published var failure: String?
    @Published var results: [URL] = []
    private var task: Process?
    private var stopping = false
    var folders: [URL] {
        if let destination { return [destination] }
        return Array(Set(sources.map {
            ($0.hasDirectoryPath ? $0 : $0.deletingLastPathComponent()).appendingPathComponent("output", isDirectory: true)
        })).sorted { $0.path < $1.path }
    }
    var selectionTitle: String {
        if sources.isEmpty { return "Drop videos or folders here" }
        if sources.count == 1 { return sources[0].lastPathComponent }
        return "\(sources.count) items selected"
    }
    func reset() { failure = nil; results = []; status = "Ready" }
    enum Selection { case videos, folders, output }
    func choose(_ kind: Selection) {
        let panel = NSOpenPanel()
        panel.canChooseDirectories = kind != .videos
        panel.canChooseFiles = kind == .videos
        panel.allowsMultipleSelection = kind != .output
        panel.canCreateDirectories = kind == .output
        panel.prompt = kind == .output ? "Save here" : "Select"
        if kind == .videos { panel.allowedContentTypes = [.quickTimeMovie, .mpeg4Movie] }
        guard panel.runModal() == .OK else { return }
        if kind == .output { reset(); destination = panel.url }
        else { receive(panel.urls) }
    }
    @discardableResult func receive(_ urls: [URL]) -> Bool {
        guard !busy, !urls.isEmpty else { return false }
        let paths = urls.map { URL(fileURLWithPath: $0.path) }
        guard urls.allSatisfy({ $0.isFileURL }), paths.allSatisfy({
            $0.hasDirectoryPath || ["mov","mp4"].contains($0.pathExtension.lowercased())
        }) else {
            failure = "Choose MOV or MP4 videos, or folders of recordings."; return false
        }
        reset()
        sources = paths.filter { item in
            item.hasDirectoryPath || !paths.contains(where: { $0.hasDirectoryPath && $0.path == item.deletingLastPathComponent().path })
        }
        return true
    }
    func stop() {
        guard let task, task.isRunning else { return }
        stopping = true
        status = "Stopping…"
        task.terminate()
    }
    func start() {
        guard !busy, !sources.isEmpty else { return }
        let outputFolders = folders
        reset()
        let process = Process()
        process.executableURL = Bundle.main.bundleURL.appendingPathComponent("Contents/Helpers/rallycut")
        var args = sources.flatMap { ["-i", $0.path] }
        if let destination { args += ["-o", destination.path] }
        args += ["--threshold", String(Int(threshold))]
        if fast { args.append("--fast") }
        if mode == .report { args.append("--timestamp-only") }
        if mode == .split { args.append("--split") }
        if precise && mode != .report { args.append("--precise") }
        if !fast && !court.isEmpty { args += ["--court",court] }
        process.arguments = args
        let pipe = Pipe()
        process.standardOutput = pipe
        process.standardError = pipe
        process.standardInput = FileHandle.nullDevice
        stopping = false
        do { try process.run() } catch { failure = error.localizedDescription; return }
        busy = true
        task = process
        status = "Opening recording…"
        DispatchQueue.global(qos: .userInitiated).async {
            var tail = [String]()
            var total = 0
            var pending = Data()
            while true {
                let data = pipe.fileHandleForReading.availableData
                if data.isEmpty && pending.isEmpty { break }
                pending.append(data)
                if data.isEmpty { pending.append(10) }
                while let end = pending.firstIndex(of: 10) {
                    let line = String(decoding: pending[..<end], as: UTF8.self)
                    pending.removeSubrange(...end)
                    if line.hasPrefix("Export: "), let marker = line.range(of: "% "),
                       let percent = Int(line[..<marker.lowerBound].dropFirst(8)) {
                        let stage = String(line[marker.upperBound...])
                        DispatchQueue.main.async {
                            if !self.stopping {
                                self.exportPercent = percent
                                self.status = stage
                            }
                        }
                        continue
                    }
                    tail.append(line)
                    if tail.count > 5 { tail.removeFirst() }
                    var message = line
                    if line.hasSuffix(" clips"), let count = Int(line.split(separator: " ").dropLast().last ?? "") {
                        total += count
                        if count > 0 { message = "Found \(count) clips • Saving results…" }
                    }
                    let update = message
                    DispatchQueue.main.async { if !self.stopping { self.exportPercent = nil; self.status = update } }
                }
            }
            process.waitUntilExit()
            let summary = tail.suffix(3).joined(separator: "\n")
            let count = total
            DispatchQueue.main.async {
                self.exportPercent = nil
                self.busy = false
                self.task = nil
                if self.stopping { self.status = "Stopped. Partial files may remain." }
                else if process.terminationStatus == 0 {
                    self.results = outputFolders
                    self.status = count == 0 ? "No rallies detected. Report saved." : "\(count) clips identified • Saved"
                } else {
                    self.status = "Processing failed"
                    self.failure = summary.isEmpty ? "The processing engine stopped unexpectedly." : summary
                }
            }
        }
    }
}

struct Dashboard: View {
    @EnvironmentObject private var updates: UpdateModel
    @Environment(\.openWindow) private var openWindow
    @EnvironmentObject private var model: Model
    @AppStorage("appearance") private var appearance = "System"
    private func applyAppearance(_ choice: String) {
        // Clearing the AppKit override restores live system appearance changes.
        switch choice {
        case "Light": NSApp.appearance = NSAppearance(named: .aqua)
        case "Dark": NSApp.appearance = NSAppearance(named: .darkAqua)
        default: NSApp.appearance = nil
        }
    }
    @Environment(\.colorScheme) private var scheme
    private var dark: Bool { scheme == .dark }
    private var accent: Color { dark ? lime : Color(red: 0.02, green: 0.39, blue: 0.29) }

    var body: some View {
        VStack(alignment: .leading, spacing: 20) {
            HStack(spacing: 12) {
                TennisMark(color: accent).frame(width: 34, height: 34)
                Text("RallyCut").font(.system(size: 29, weight: .bold, design: .rounded))
                Spacer()
                Picker("Appearance", selection: $appearance) {
                    ForEach(["System","Light","Dark"], id: \.self) { Text($0).tag($0) }
                }.pickerStyle(.segmented).labelsHidden().frame(width: 205).help("Appearance")
            }
            if let info = updates.release, info.available {
                Button("RallyCut \(info.version) is available — View update") { openWindow(id: "about") }
            }
            VStack(alignment: .leading, spacing: 18) {
                VStack(spacing: 10) {
                    Image(systemName: model.sources.isEmpty ? "square.and.arrow.down" : "film")
                        .font(.system(size: 24)).foregroundStyle(accent)
                    Text(model.selectionTitle).font(.headline).lineLimit(1).truncationMode(.middle)
                    if !model.sources.isEmpty {
                        Text(model.sources.map(\.lastPathComponent).joined(separator: "  •  "))
                            .foregroundStyle(.secondary).lineLimit(1).truncationMode(.middle)
                            .help(model.sources.map(\.path).joined(separator: "\n"))
                    }
                    HStack {
                        Button("Choose Videos…") { model.choose(.videos) }
                        Button("Choose Folder…") { model.choose(.folders) }
                    }
                }.padding(.horizontal).frame(maxWidth: .infinity).frame(height: 152)
                .background(accent.opacity(model.hovering ? 0.15 : 0.045), in: RoundedRectangle(cornerRadius: 14))
                .overlay(RoundedRectangle(cornerRadius: 14).strokeBorder(accent.opacity(0.5),style: StrokeStyle(lineWidth: 1,dash: [6,5])).allowsHitTesting(false))
                .contentShape(Rectangle())
                .dropDestination(for: URL.self) { urls, _ in
                    model.receive(urls)
                } isTargeted: { model.hovering = $0 }
                VStack(alignment: .leading, spacing: 8) {
                    Text("Export").font(.headline)
                    Picker("Export", selection: $model.mode) {
                        ForEach(Mode.allCases, id: \.self) { Text($0.rawValue).tag($0) }
                    }.labelsHidden().pickerStyle(.segmented)
                    Text(model.mode.detail).foregroundStyle(.secondary).font(.callout)
                }
                HStack {
                    Image(systemName: "folder").foregroundStyle(accent)
                    Text(model.folders.count > 1 ? "Output folder in each input directory" : (model.folders.first?.path ?? "Output folder beside the recording")).lineLimit(1).truncationMode(.middle)
                    Spacer()
                    if model.destination != nil {
                        Button("Reset") { model.destination = nil; model.reset() }
                    }
                    Button("Change…") { model.choose(.output) }
                }
                Divider()
                DisclosureGroup("Detection and quality", isExpanded: $model.advanced) {
                    VStack(alignment: .leading, spacing: 12) {
                        Toggle("Fast mode • Use audio only", isOn: $model.fast)
                        Toggle("Precise cuts • Re-encode video and audio", isOn: $model.precise).disabled(model.mode == .report)
                        HStack {
                            Text("Detection threshold")
                            Slider(value: $model.threshold, in: 3...25, step: 1)
                            Text("\(Int(model.threshold))").monospacedDigit()
                        }.help("Raise the threshold to reduce false hits. Default 9.")
                        HStack {
                            Text("Court area (%)")
                            TextField("Default • or left, top, width, height", text: $model.court)
                        }.disabled(model.fast)
                    }.padding(.top, 10)
                }
            }.disabled(model.busy || updates.installing)
            if let percent = model.exportPercent {
                HStack {
                    ProgressView(value: Double(percent), total: 100).tint(accent)
                    Text("\(percent)%").monospacedDigit()
                }
            }
            HStack(spacing: 10) {
                if model.busy && model.exportPercent == nil { ProgressView().controlSize(.small) }
                Text(model.status).foregroundStyle(.secondary).lineLimit(2).truncationMode(.middle)
                Spacer()
                if model.busy { Button("Stop") { model.stop() } }
                else {
                    if model.results.count > 1 {
                        Menu("Open folder") {
                            ForEach(model.results, id: \.self) { url in
                                Button(url.path) { NSWorkspace.shared.open(url) }
                            }
                        }
                    } else if let folder = model.results.first {
                        Button("Open folder") { NSWorkspace.shared.open(folder) }
                    }
                    Button("Process") { model.start() }.keyboardShortcut(.defaultAction)
                        .disabled(model.sources.isEmpty || updates.installing).tint(accent).foregroundStyle(dark ? ink : Color.white).buttonStyle(.borderedProminent)
                }
            }.controlSize(.large)
        }
        .padding(28).padding(.top, 12).frame(width: 588)
        .background(LinearGradient(colors: dark ? [ink,Color(white: 0.085)] : [Color(red: 0.93, green: 0.98, blue: 0.95),Color.white], startPoint: .topLeading, endPoint: .bottomTrailing))
        .onAppear { applyAppearance(appearance) }
        .onChange(of: appearance) { choice in applyAppearance(choice) }
        .alert("RallyCut", isPresented: Binding(get:{model.failure != nil}, set:{if !$0 {model.failure = nil}})) {
            Button("OK") { model.failure = nil }
        } message: { Text(model.failure ?? "") }
    }
}
