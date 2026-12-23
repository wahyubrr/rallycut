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
    @Published var previewPosition = 25.0
    @Published var previewSource: URL?
    @Published var previewImage: CGImage?
    @Published var previewFailed = false
    @Published var sources: [URL] = [] {
        didSet { previewSource = sources.first }
    }
    @Published var destination: URL?
    @Published var mode = Mode.combined
    enum Detection: String, CaseIterable {
        case standard = "Standard", fast = "Fast", highlight = "Highlight"

        var summary: String {
            switch self {
            case .standard: return "Checks court movement around likely hit sounds."
            case .fast: return "Uses hit sounds alone for faster processing."
            case .highlight: return "Keeps exchanges that meet your minimum hit count. Requires audio."
            }
        }
    }
    @Published var detection = Detection.standard
    @Published var smartCrop = false
    @Published var playerAI = false
    let hasPlayerAI = Bundle.main.url(forResource: "yolo11n-pose", withExtension: "onnx") != nil
    @Published var trackNet = false
    let hasTrackNet = Bundle.main.url(forResource: "tracknet-ball", withExtension: "onnx") != nil
    @Published var ballTrail = false
    @Published var portrait = true
    @Published var zoom = 1.0
    @Published var vertical: Double?
    var verticalArgs: [String] { vertical.map { ["--vertical", String(Int($0))] } ?? [] }
    @Published var settingsHeight: CGFloat = 460
    @Published var fullVideo = false
    var cropping: Bool { smartCrop && mode != .report }
    var cropOnly: Bool { cropping && fullVideo && mode == .combined }
    @Published var precise = false
    @Published var minimumHits = 3
    @Published var hitGap = 4.0
    @Published var leadIn = 2.5
    @Published var followThrough = 2.5
    @Published var allowMissed = true
    @Published var verifyMotion = true
    @Published var verifyStrokes = true
    @Published var threshold = 9.0
    @Published var court = ""
    var courtArgs: [String] {
        return detection != .fast && !court.isEmpty ? ["--court", court] : []
    }
    @Published var hovering = false
    @Published var advanced = false
    @Published var busy = false
    @Published var exportPercent: Int?
    @Published var status = "Ready"
    @Published var failure: String?
    @Published var results: [URL] = []
    private var task: Process?
    private var stopping = false
    var processingNote: String? {
        let analyzing = exportPercent == nil && !cropOnly
        if cropping && (playerAI || trackNet) {
            return "Smart Crop with AI tracking can take longer than the recording."
        }
        if cropping {
            return "Smart Crop tracks the action and re-encodes the video. This can take several minutes."
        }
        if mode != .report && precise {
            return "Precise cuts re-encode video and audio. This can take several minutes."
        }
        if analyzing && detection != .fast && (detection == .standard || verifyMotion) {
            return "Analyzing the full recording for rallies can take several minutes."
        }
        if sources.count > 1 || sources.first?.hasDirectoryPath == true {
            return "RallyCut processes recordings one at a time. Large batches can take a while."
        }
        return nil
    }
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
        if cropping {
            args += ["--smart-crop", portrait ? "portrait" : "landscape", "--zoom", String(zoom)]
            if trackNet { args.append("--tracknet") }
            if playerAI { args.append("--player-ai") }
            args += verticalArgs
            if ballTrail { args.append("--ball-trail") }
            if cropOnly { args.append("--crop-only") }
        }
        if detection == .highlight && !cropOnly {
            args += ["--highlight", "--min-hits", String(minimumHits), "--hit-gap", String(hitGap),
                     "--lead-in", String(leadIn), "--follow-through", String(followThrough)]
            if !allowMissed { args.append("--strict-gap") }
            if !verifyMotion { args.append("--audio-only") }
            else if !verifyStrokes { args.append("--basic-motion") }
        }
        if detection == .fast && !cropOnly { args.append("--fast") }
        if mode == .report { args.append("--timestamp-only") }
        if mode == .split { args.append("--split") }
        if precise && !cropping && mode != .report { args.append("--precise") }
        args += courtArgs
        process.arguments = args
        let pipe = Pipe()
        process.standardOutput = pipe
        process.standardError = pipe
        process.standardInput = FileHandle.nullDevice
        stopping = false
        let scratch = prepareInference(process, args)
        do { try process.run() } catch {
            if let scratch { try? FileManager.default.removeItem(at: scratch) }
            failure = error.localizedDescription
            return
        }
        busy = true
        task = process
        status = "Opening recording…"
        DispatchQueue.global(qos: .userInitiated).async {
            var tail = [String]()
            var total = 0
            var hardwareFallback = false
            var pending = Data()
            while true {
                let data = pipe.fileHandleForReading.availableData
                if data.isEmpty && pending.isEmpty { break }
                pending.append(data)
                if data.isEmpty { pending.append(10) }
                while let end = pending.firstIndex(of: 10) {
                    let line = String(decoding: pending[..<end], as: UTF8.self)
                    pending.removeSubrange(...end)
                    if line.contains("hwaccel initialisation returned error") || line.contains("Retrying on CPU") || line.contains("Core ML unavailable") { hardwareFallback = true }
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
            if let scratch { try? FileManager.default.removeItem(at: scratch) }
            let summary = tail.suffix(3).joined(separator: "\n")
            let count = total
            let usedFallback = hardwareFallback
            DispatchQueue.main.async {
                self.exportPercent = nil
                self.busy = false
                self.task = nil
                if self.stopping { self.status = "Stopped. Partial files may remain." }
                else if process.terminationStatus == 0 {
                    self.results = outputFolders
                    self.status = count == 0 ? "No rallies detected. Report saved." : "\(count) clips identified • Saved"
                    if usedFallback { self.status += " • CPU fallback used" }
                } else {
                    self.status = "Processing failed"
                    self.failure = summary.isEmpty ? "The processing engine stopped unexpectedly." : summary
                }
            }
        }
    }
}

// Each Core ML compiler gets a private working directory. This also
// isolates an outgoing preview from its replacement during scrubbing.
private func prepareInference(_ process: Process, _ args: [String]) -> URL? {
    guard !args.contains("--cpu-only"), args.contains("--tracknet") || args.contains("--player-ai") else { return nil }
    let dir = FileManager.default.temporaryDirectory.appendingPathComponent("RallyCut-\(UUID().uuidString)", isDirectory: true)
    do {
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: false,
                                                attributes: [.posixPermissions: 0o700])
    } catch { return nil }
    var env = ProcessInfo.processInfo.environment
    env["TMPDIR"] = dir.path + "/"
    process.environment = env
    return dir
}

private func previewBytes(_ args: [String]) async -> Data? {
    guard !Task.isCancelled else { return nil }
    let process = Process()
    process.executableURL = Bundle.main.bundleURL.appendingPathComponent("Contents/Helpers/rallycut")
    process.arguments = args
    let pipe = Pipe()
    process.standardOutput = pipe
    let scratch = prepareInference(process, args)
    defer { if let scratch { try? FileManager.default.removeItem(at: scratch) } }
    do { try process.run() } catch { return nil }
    return await withTaskCancellationHandler(operation: {
        await Task.detached(priority: .userInitiated) { () -> Data? in
            let bytes = pipe.fileHandleForReading.readDataToEndOfFile()
            process.waitUntilExit()
            return process.terminationStatus == 0 ? bytes : nil
        }.value
    }, onCancel: {
        if process.isRunning { process.terminate() }
    })
}

private func previewFrame(_ data: Data?, _ w: Int, _ h: Int) -> CGImage? {
        guard let data, data.count == w*h*4, let provider = CGDataProvider(data: data as CFData),
              let image = CGImage(width: w, height: h, bitsPerComponent: 8, bitsPerPixel: 32,
                                  bytesPerRow: w*4, space: CGColorSpaceCreateDeviceRGB(),
                                  bitmapInfo: CGBitmapInfo(rawValue: CGImageAlphaInfo.last.rawValue),
                                  provider: provider, decode: nil, shouldInterpolate: true, intent: .defaultIntent)
        else { return nil }
        return image
}

@MainActor
private final class PreviewPlayer: ObservableObject {
    @Published var image: CGImage?
    @Published var loading = false
    @Published var playing = false
    @Published var failed = false
    private var frames = Data()
    private var index = 0
    private var task: Task<Void, Never>?
    private var portrait = true
    private let stride = 384 * 216 * 4

    func reset() {
        task?.cancel()
        task = nil
        frames = Data()
        index = 0
        image = nil
        playing = false
        loading = false
        failed = false
    }

    func toggle(_ args: [String], portrait: Bool) {
        if playing {
            task?.cancel()
            playing = false
            return
        }
        self.portrait = portrait
        failed = false
        loading = frames.isEmpty
        task = Task {
            if frames.isEmpty {
                let bytes = await previewBytes(args + ["--preview-play"])
                guard !Task.isCancelled else { return }
                loading = false
                guard let bytes, !bytes.isEmpty, bytes.count % stride == 0 else {
                    failed = true
                    return
                }
                frames = bytes
            }
            playing = true
            let start = ProcessInfo.processInfo.systemUptime
            let first = index
            while !Task.isCancelled {
                let offset = index * stride
                image = previewFrame(frames.subdata(in: offset..<(offset + stride)),
                                     portrait ? 216 : 384, portrait ? 384 : 216)
                index += 1
                if index >= frames.count / stride {
                    index = 0
                    playing = false
                    return
                }
                let delay = start + Double(index - first) / 20 - ProcessInfo.processInfo.systemUptime
                do { try await Task.sleep(nanoseconds: UInt64(max(0, delay) * 1e9)) }
                catch { return }
            }
        }
    }
}

private struct CropPreview: View {
    @StateObject private var player = PreviewPlayer()
    @EnvironmentObject private var model: Model

    private var arguments: [String] {
        guard let source = model.previewSource ?? model.sources.first else { return [] }
        var args = ["-i", source.path, "--smart-crop", model.portrait ? "portrait" : "landscape",
                    "--zoom", String(model.zoom), "--preview-percent", String(Int(model.previewPosition))]
        if model.trackNet { args.append("--tracknet") }
        if model.playerAI { args.append("--player-ai") }
        args += model.verticalArgs
        if model.ballTrail { args.append("--ball-trail") }
        args += model.courtArgs
        return args
    }

    private func refresh(_ args: [String]) async {
        player.reset()
        model.previewFailed = false
        model.previewImage = nil
        guard !args.isEmpty else { return }
        do { try await Task.sleep(nanoseconds: 250_000_000) } catch { return }
        let portrait = model.portrait
        let data = await previewBytes(args)
        guard !Task.isCancelled, args == arguments else { return }
        let w = portrait ? 288 : 512
        let h = portrait ? 512 : 288
        model.previewImage = previewFrame(data, w, h)
        model.previewFailed = model.previewImage == nil
    }

    var body: some View {
        VStack(spacing: 7) {
            HStack {
                Text("Crop preview").font(.headline)
                Spacer()
                if model.sources.count > 1 {
                    Picker("Preview source", selection: $model.previewSource) {
                        ForEach(model.sources, id: \.self) { url in
                            Text(url.lastPathComponent).tag(Optional(url))
                        }
                    }.labelsHidden().frame(maxWidth: 260)
                }
            }
            if model.sources.isEmpty {
                Text("Choose a video to preview the crop.").foregroundStyle(.secondary)
            } else {
                ZStack {
                    Color.black
                    if let image = player.image ?? model.previewImage {
                        Image(decorative: image, scale: 1).resizable().scaledToFit()
                    } else if model.previewFailed {
                        Text("Preview unavailable. Try another position or video.").foregroundStyle(.white)
                    } else {
                        ProgressView().controlSize(.small).colorScheme(.dark)
                    }
                }.frame(height: 210).clipShape(RoundedRectangle(cornerRadius: 9))
                HStack {
                    Button {
                        player.toggle(arguments, portrait: model.portrait)
                    } label: {
                        Label(player.playing ? "Pause" : "Play", systemImage: player.playing ? "pause.fill" : "play.fill")
                    }.disabled(player.loading)
                    Slider(value: $model.previewPosition, in: 0...99, step: 1).accessibilityLabel("Preview position")
                    Text("\(Int(model.previewPosition))%").monospacedDigit().frame(width: 40)
                }
                if player.loading {
                    HStack { ProgressView().controlSize(.small); Text("Preparing camera pan…") }
                } else {
                    Text(player.failed ? "Playback unavailable. Try another position." : "Up to 5 seconds • Auto-pan • No sound or trail")
                        .font(.caption).foregroundStyle(.secondary)
                }
            }
        }.task(id: arguments) { await refresh(arguments) }
        .onDisappear { player.reset() }
        .onChange(of: model.busy) { busy in if busy { player.reset() } }
    }
}

private struct HighlightOptions: View {
    @EnvironmentObject private var model: Model
    private func seconds(_ label: String, _ value: Binding<Double>, _ range: ClosedRange<Double>) -> some View {
        HStack {
            Text(label).frame(width: 150, alignment: .leading)
            Slider(value: value, in: range, step: 0.5)
            Text(String(format: "%.1f s", value.wrappedValue)).monospacedDigit()
        }
    }
    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            Stepper("Minimum hits per rally   \(model.minimumHits)", value: $model.minimumHits, in: 3...30)
            seconds("Maximum hit gap", $model.hitGap, 2...8)
            seconds("Before first hit", $model.leadIn, 0...10)
            seconds("After last hit", $model.followThrough, 0...10)
            Toggle("Allow missed hits", isOn: $model.allowMissed)
                .help("Bridge a longer pause when nearby hits match the rhythm. Only detected hits count.")
            Toggle("Verify player movement", isOn: $model.verifyMotion)
            if model.verifyMotion {
                Toggle("Require two stroke-like movements", isOn: $model.verifyStrokes)
                    .help("Checks for swings and filters repeated bounces near a stationary player before counting hits.")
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

    private var settings: some View {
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
            cropCard
            VStack(alignment: .leading, spacing: 8) {
                Text("Export").font(.headline)
                Picker("Export", selection: $model.mode) {
                    ForEach(Mode.allCases, id: \.self) { Text($0.rawValue).tag($0) }
                }.labelsHidden().pickerStyle(.segmented)
                Text(model.cropOnly ? "One cropped video per recording. Rally detection is skipped." : model.mode.detail).foregroundStyle(.secondary).font(.callout)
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
            Label("Hardware acceleration • Automatic", systemImage: "bolt.fill").font(.callout).foregroundStyle(.secondary)
                .help("Use Core ML for AI tracking and VideoToolbox for video encoding when available. Stream copy keeps the original quality.")
            Divider()
            if !model.cropOnly {
            DisclosureGroup("Detection and quality", isExpanded: $model.advanced) {
                VStack(alignment: .leading, spacing: 12) {
                    Picker("Detection", selection: $model.detection) {
                        ForEach(Model.Detection.allCases, id: \.self) { Text($0.rawValue).tag($0) }
                    }.pickerStyle(.menu)
                    if model.detection == .highlight { HighlightOptions() }
                    Text(model.detection.summary)
                        .font(.caption).foregroundStyle(.secondary)
                    Toggle("Precise cuts • Re-encode video and audio", isOn: $model.precise).disabled(model.mode == .report || model.cropping)
                    HStack {
                        Text("Detection threshold")
                        Slider(value: $model.threshold, in: 3...25, step: 1)
                        Text("\(Int(model.threshold))").monospacedDigit()
                    }.help("Raise the threshold to reduce false hits. Default 9.")
                    HStack {
                        Text("Court area (%)")
                        TextField("Default • or left, top, width, height", text: $model.court)
                    }.disabled(model.detection == .fast)
                }.padding(.top, 10)
            }
            }
        }.disabled(model.busy || updates.installing)
    }

    private var verticalControl: some View {
        VStack(alignment: .leading, spacing: 4) {
            HStack {
                Text("Vertical position").font(.headline)
                Spacer()
                Text(model.vertical.map { "\(Int($0))%" } ?? "Court center").monospacedDigit()
                Button("Reset") { model.vertical = nil }.disabled(model.vertical == nil)
            }
            HStack {
                Text("Top")
                Slider(value: Binding(get: { model.vertical ?? 50 }, set: { model.vertical = $0 }),
                       in: 0...100, step: 1).tint(accent).accessibilityLabel("Vertical position")
                Text("Bottom")
            }
            Text("Position stays fixed. Zoom in if the frame already uses the full height.")
                .font(.caption).foregroundStyle(.secondary)
        }
    }

    private var cropCard: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack(spacing: 14) {
                Image(systemName: "crop")
                    .font(.system(size: 21, weight: .semibold))
                    .foregroundStyle(dark ? ink : .white)
                    .frame(width: 42, height: 42)
                    .background(accent, in: RoundedRectangle(cornerRadius: 11))
                VStack(alignment: .leading, spacing: 3) {
                    Text("Smart Crop").font(.system(size: 18, weight: .bold, design: .rounded))
                    Text(model.mode == .report ? "Available for video exports" : "Horizontal auto-pan  •  Fixed zoom and height")
                        .foregroundStyle(.secondary).font(.callout)
                }
                Spacer()
                Toggle("Smart Crop", isOn: $model.smartCrop)
                    .labelsHidden().toggleStyle(.switch).controlSize(.large).tint(accent)
            }
            if model.cropping {
                Picker("Framing", selection: $model.portrait) {
                    Text("Portrait  9:16").tag(true)
                    Text("Landscape  16:9").tag(false)
                }.labelsHidden().pickerStyle(.segmented)
                HStack {
                    Text("Fixed zoom").font(.headline)
                    Slider(value: $model.zoom, in: 1...3, step: 0.05).tint(accent)
                    Text(String(format: "%.2f×", model.zoom)).monospacedDigit().frame(width: 55)
                }
                if model.hasPlayerAI {
                    Picker("Player tracking", selection: $model.playerAI) {
                        Text("Standard").tag(false)
                        Text("Smart AI").tag(true)
                    }.pickerStyle(.segmented)
                    if model.playerAI {
                        Text("Tracks both players locally. Preview and export take longer.")
                            .font(.caption).foregroundStyle(.secondary)
                    }
                }
                verticalControl
                if model.hasTrackNet {
                    Toggle("TrackNet ball tracking", isOn: $model.trackNet)
                    if model.trackNet {
                        Text("Uses multiple frames to follow ball flight. Preview and export take longer. Turn on Ball Trail to show the path.")
                            .font(.caption).foregroundStyle(.secondary)
                    }
                }
                Toggle("Ball Trail", isOn: $model.ballTrail)
                    .help("Show a fading trail behind the detected ball in preview and export.")
                CropPreview()
                if model.mode == .combined {
                    Toggle("Crop full video without cutting rallies", isOn: $model.fullVideo)
                }
                Text(model.zoom == 1 ? "Cropping re-encodes video. At 1×, panning needs extra width." : "Cropping re-encodes video. The zoom stays fixed throughout.")
                    .font(.caption).foregroundStyle(.secondary)
            }
        }.padding(15).frame(maxWidth: .infinity)
        .background(accent.opacity(model.cropping ? 0.12 : 0.065), in: RoundedRectangle(cornerRadius: 15))
        .overlay(RoundedRectangle(cornerRadius: 15).stroke(accent.opacity(model.cropping ? 0.65 : 0.25)))
        .disabled(model.mode == .report)
    }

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
            ScrollView {
                settings
                .padding(4)
                .background(GeometryReader { geometry in
                    Color.clear.onAppear { model.settingsHeight = geometry.size.height }
                        .onChange(of: geometry.size.height) { model.settingsHeight = $0 }
                })
            }
            .frame(height: min(model.settingsHeight, max(240, (NSScreen.main?.visibleFrame.height ?? 900) - 290 - (model.processingNote == nil ? 0 : 66))))
            if let note = model.processingNote {
                Label {
                    Text(note).font(.callout).fixedSize(horizontal: false, vertical: true)
                } icon: {
                    Image(systemName: "clock").foregroundStyle(accent)
                }
                .padding(10).frame(maxWidth: .infinity, alignment: .leading)
                .background(accent.opacity(0.10), in: RoundedRectangle(cornerRadius: 10))
            }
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
