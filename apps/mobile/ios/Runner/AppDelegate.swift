import AVKit
import Flutter
import Photos
import PhotosUI
import UIKit
import UniformTypeIdentifiers

@main
@objc
class AppDelegate: FlutterAppDelegate, FlutterImplicitEngineDelegate,
  PHPickerViewControllerDelegate, UIDocumentPickerDelegate
{
  private var channel: FlutterMethodChannel!
  private var picking: FlutterResult?
  private var source: URL?
  private var sourceName = "RallyCut"
  private var output: ExportBatch?
  private var job: Conversion?

  func didInitializeImplicitFlutterEngine(_ bridge: FlutterImplicitEngineBridge) {
    GeneratedPluginRegistrant.register(with: bridge.pluginRegistry)
    channel = FlutterMethodChannel(
      name: "rallycut/video", binaryMessenger: bridge.applicationRegistrar.messenger())
    channel.setMethodCallHandler { [weak self] call, result in
      self?.handle(call, result)
    }
  }

  private func handle(_ call: FlutterMethodCall, _ result: @escaping FlutterResult) {
    let key = "rallycut.editor.v1"
    if call.method == "loadSettings" {
      result(UserDefaults.standard.dictionary(forKey: key))
      return
    }
    if call.method == "saveSettings", let settings = call.arguments as? [String: Any] {
      UserDefaults.standard.set(settings, forKey: key)
      result(nil)
      return
    }
    if call.method == "cancel" {
      job?.cancel()
      result(nil)
      return
    }
    guard job == nil, picking == nil,
      let root = UIApplication.shared.connectedScenes
        .compactMap({ $0 as? UIWindowScene }).first(where: {
          $0.activationState == .foregroundActive
        })?
        .windows.first(where: { $0.isKeyWindow })?.rootViewController
    else {
      result(failure("Return to RallyCut and try again."))
      return
    }
    switch call.method {
    case "photos":
      var config = PHPickerConfiguration()
      config.filter = .videos
      config.preferredAssetRepresentationMode = .current
      let picker = PHPickerViewController(configuration: config)
      picker.delegate = self
      picking = result
      root.present(picker, animated: true)
    case "files":
      let picker = UIDocumentPickerViewController(forOpeningContentTypes: [.movie], asCopy: true)
      picker.delegate = self
      picking = result
      root.present(picker, animated: true)
    case "convert":
      guard let url = source, let args = call.arguments as? [String: NSNumber],
        let mode = args["mode"]?.int32Value, (0...2).contains(mode)
      else {
        result(failure("Choose a recording first."))
        return
      }
      let task = Conversion()
      let name = sourceName
      job = task
      UIApplication.shared.isIdleTimerDisabled = true
      DispatchQueue.global(qos: .userInitiated).async {
        let outcome = Result {
          try task.run(url, name, mode, args) { stage, fraction in
            DispatchQueue.main.async {
              self.channel.invokeMethod(
                "progress", arguments: ["stage": stage, "fraction": fraction])
            }
          }
        }
        DispatchQueue.main.async {
          self.job = nil
          UIApplication.shared.isIdleTimerDisabled = false
          switch outcome {
          case .success(let batch):
            if task.cancelled {
              batch.remove()
              result(failure("Conversion cancelled."))
              return
            }
            self.output?.remove()
            self.output = batch
            result(["count": batch.count, "seconds": batch.seconds,
                    "files": batch.files.map { $0.lastPathComponent }])
          case .failure(let error):
            result(failure(task.cancelled ? "Conversion cancelled." : error.localizedDescription))
          }
        }
      }
    case "save", "preview", "share":
      let preview = call.arguments as? [String: Any]
      let selection = (preview?["index"] as? Int).map { [$0] }
      guard let batch = output, let indices = selection ?? (call.arguments as? [Int]),
        !indices.isEmpty, indices.allSatisfy({ batch.files.indices.contains($0) })
      else {
        result(failure("Choose an exported clip first."))
        return
      }
      let urls = indices.map { batch.files[$0] }
      if call.method == "preview" {
        let session = AVAudioSession.sharedInstance()
        do {
          // Media playback stays audible when the iPhone is in Silent Mode.
          try session.setCategory(.playback, mode: .moviePlayback)
          try session.setActive(true)
        } catch {
          result(failure("Could not start preview audio. " + error.localizedDescription))
          return
        }
        let clips = ClipPreview(batch: batch, start: indices[0],
          saved: Set(preview?["saved"] as? [Int] ?? []), result: result)
        let navigation = UINavigationController(rootViewController: clips)
        navigation.overrideUserInterfaceStyle = .dark
        navigation.modalPresentationStyle = .fullScreen
        root.present(navigation, animated: true) { clips.playCurrent() }
        return
      }
      if call.method == "share" {
        let share = UIActivityViewController(activityItems: urls, applicationActivities: nil)
        share.popoverPresentationController?.sourceView = root.view
        share.popoverPresentationController?.sourceRect = CGRect(
          x: root.view.bounds.midX, y: root.view.bounds.midY, width: 1, height: 1)
        root.present(share, animated: true)
        result(nil)
        return
      }
      saveVideosToPhotos(urls) { message in
        result(message.map(failure))
      }
    default: result(FlutterMethodNotImplemented)
    }
  }

  func documentPickerWasCancelled(_ controller: UIDocumentPickerViewController) { selected(nil) }
  func documentPicker(_ controller: UIDocumentPickerViewController, didPickDocumentsAt urls: [URL])
  {
    selected(urls.first)
  }
  func picker(_ picker: PHPickerViewController, didFinishPicking results: [PHPickerResult]) {
    picker.dismiss(animated: true)
    guard let provider = results.first?.itemProvider else {
      selected(nil)
      return
    }
    provider.loadFileRepresentation(forTypeIdentifier: UTType.movie.identifier) { url, error in
      do {
        guard let url else { throw error ?? problem("Could not load this video from Photos.") }
        let copy = temporary(url.pathExtension)
        try FileManager.default.copyItem(at: url, to: copy)
        DispatchQueue.main.async { self.selected(copy, name: provider.suggestedName) }
      } catch {
        DispatchQueue.main.async {
          self.picking?(failure(error.localizedDescription))
          self.picking = nil
        }
      }
    }
  }
  private func selected(_ url: URL?, name: String? = nil) {
    defer { picking = nil }
    guard let url else {
      picking?(nil)
      return
    }
    if let old = source, old != url {
      try? FileManager.default.removeItem(at: old)
    }
    source = url
    let stem = ((name ?? url.lastPathComponent) as NSString).deletingPathExtension
    sourceName = stem.isEmpty ? "RallyCut" : String(stem.prefix(48)).replacingOccurrences(of: "/", with: "-")
    output?.remove()
    output = nil
    picking?(name ?? url.lastPathComponent)
  }
}

private func saveVideosToPhotos(_ urls: [URL], completion: @escaping (String?) -> Void) {
  PHPhotoLibrary.requestAuthorization(for: .addOnly) { status in
    guard status == .authorized || status == .limited else {
      DispatchQueue.main.async {
        completion("Allow RallyCut to add videos in Photos settings or save to Files instead.")
      }
      return
    }
    PHPhotoLibrary.shared().performChanges({
      for url in urls {
        let change = PHAssetCreationRequest.forAsset()
        change.addResource(with: .video, fileURL: url, options: nil)
      }
    }) { saved, error in
      DispatchQueue.main.async {
        completion(saved ? nil : (error?.localizedDescription ?? "Could not save to Photos."))
      }
    }
  }
}

// Keep controls outside the pager so scrubbing cannot trigger a clip swipe.
private final class PlaybackBar: UIView {
  private let elapsed = UILabel()
  private let duration = UILabel()
  private let timeline = UISlider()
  private let play = UIButton(type: .system)
  private let sound = UIButton(type: .system)
  let share = UIButton(type: .system)
  private var player: AVPlayer?
  private var clock: Any?
  private var status: NSKeyValueObservation?
  private var muted = false

  init() {
    super.init(frame: .zero)
    tintColor = .white
    for label in [elapsed, duration] {
      label.font = .monospacedDigitSystemFont(ofSize: 12, weight: .medium)
      label.textColor = .secondaryLabel
      label.setContentCompressionResistancePriority(.required, for: .horizontal)
      label.text = "0:00"
    }
    timeline.accessibilityLabel = "Playback position"
    timeline.minimumTrackTintColor = UIColor(red: 0.8, green: 0.97, blue: 0.35, alpha: 1)
    timeline.addTarget(self, action: #selector(scrub), for: .valueChanged)
    let timeRow = UIStackView(arrangedSubviews: [elapsed, timeline, duration])
    timeRow.spacing = 12
    timeRow.alignment = .center
    let back = UIButton(type: .system)
    let forward = UIButton(type: .system)
    back.setImage(UIImage(systemName: "gobackward.10"), for: .normal)
    forward.setImage(UIImage(systemName: "goforward.10"), for: .normal)
    back.accessibilityLabel = "Rewind 10 seconds"
    forward.accessibilityLabel = "Forward 10 seconds"
    back.addTarget(self, action: #selector(rewind), for: .touchUpInside)
    forward.addTarget(self, action: #selector(advance), for: .touchUpInside)
    play.addTarget(self, action: #selector(togglePlayback), for: .touchUpInside)
    sound.addTarget(self, action: #selector(toggleSound), for: .touchUpInside)
    share.setImage(UIImage(systemName: "square.and.arrow.up"), for: .normal)
    share.accessibilityLabel = "Share current video"
    for button in [back, forward, play, sound, share] {
      button.setPreferredSymbolConfiguration(
        UIImage.SymbolConfiguration(pointSize: button === play ? 28 : 21, weight: .medium),
        forImageIn: .normal)
    }
    let buttons = UIStackView(arrangedSubviews: [sound, back, play, forward, share])
    buttons.distribution = .fillEqually
    let stack = UIStackView(arrangedSubviews: [timeRow, buttons])
    stack.axis = .vertical
    stack.translatesAutoresizingMaskIntoConstraints = false
    addSubview(stack)
    NSLayoutConstraint.activate([
      stack.centerXAnchor.constraint(equalTo: centerXAnchor),
      stack.widthAnchor.constraint(lessThanOrEqualToConstant: 520),
      stack.widthAnchor.constraint(lessThanOrEqualTo: widthAnchor, constant: -32),
      stack.topAnchor.constraint(equalTo: topAnchor),
      stack.bottomAnchor.constraint(equalTo: bottomAnchor),
      timeRow.heightAnchor.constraint(equalToConstant: 44),
      buttons.heightAnchor.constraint(equalToConstant: 48),
    ])
    let fill = stack.widthAnchor.constraint(equalTo: widthAnchor, constant: -32)
    fill.priority = .defaultHigh
    fill.isActive = true
  }

  required init?(coder: NSCoder) { fatalError("Use init()") }

  func attach(_ next: AVPlayer) {
    detach()
    player = next
    updateSound()
    timeline.value = 0
    updateTime()
    status = next.observe(\.timeControlStatus, options: [.initial, .new]) { [weak self] _, _ in
      DispatchQueue.main.async { self?.updatePlayback() }
    }
    clock = next.addPeriodicTimeObserver(
      forInterval: CMTime(value: 1, timescale: 4), queue: .main
    ) { [weak self] _ in self?.updateTime() }
  }

  func detach() {
    if let clock { player?.removeTimeObserver(clock) }
    clock = nil
    status = nil
    player = nil
  }

  deinit {
    if let clock { player?.removeTimeObserver(clock) }
  }

  private var length: Double {
    guard let seconds = player?.currentItem?.duration.seconds, seconds.isFinite else { return 0 }
    return max(0, seconds)
  }

  private func timestamp(_ seconds: Double) -> String {
    let value = Int(max(0, seconds))
    return String(format: "%d:%02d", value / 60, value % 60)
  }

  private func updateTime() {
    guard let player, !timeline.isTracking else { return }
    let total = length
    timeline.isEnabled = total > 0
    timeline.maximumValue = Float(total)
    let time = player.currentTime().seconds
    timeline.value = time.isFinite ? Float(time) : 0
    elapsed.text = timestamp(Double(timeline.value))
    duration.text = timestamp(total)
    timeline.accessibilityValue = elapsed.text
  }

  private func updatePlayback() {
    let paused = player?.timeControlStatus == .paused
    play.setImage(UIImage(systemName: paused ? "play.fill" : "pause.fill"), for: .normal)
    play.accessibilityLabel = paused ? "Play" : "Pause"
    updateTime()
  }

  @objc private func togglePlayback() {
    guard let player else { return }
    if player.timeControlStatus == .paused {
      if length > 0 && player.currentTime().seconds >= length - 0.01 {
        player.seek(to: .zero)
      }
      player.play()
    } else {
      player.pause()
    }
  }

  private func seek(_ seconds: Double) {
    guard length > 0, seconds.isFinite else { return }
    let target = min(length, max(0, seconds))
    timeline.value = Float(target)
    player?.seek(to: CMTime(seconds: target, preferredTimescale: 600),
                 toleranceBefore: .zero, toleranceAfter: .zero)
    elapsed.text = timestamp(target)
    timeline.accessibilityValue = elapsed.text
  }

  @objc private func scrub() { seek(Double(timeline.value)) }
  @objc private func rewind() { seek(Double(timeline.value) - 10) }
  @objc private func advance() { seek(Double(timeline.value) + 10) }

  @objc private func toggleSound() {
    muted.toggle()
    updateSound()
  }

  private func updateSound() {
    player?.isMuted = muted
    sound.setImage(UIImage(systemName: muted ? "speaker.slash.fill" : "speaker.wave.2.fill"), for: .normal)
    sound.accessibilityLabel = muted ? "Unmute" : "Mute"
  }
}

// The pager owns only the visible player and nearby pages. Start playback
// after a completed swipe so dragging back never starts a second soundtrack.
// All positions are in source time, including the padding outside the selection.
private final class TrimStrip: UIControl {
  private enum Drag { case start, end, cursor }
  private var drag = Drag.cursor
  private var offset: CGFloat = 0
  private let inset: CGFloat = 24
  private let generator: AVAssetImageGenerator
  private var frames = [UIImage?](repeating: nil, count: 14)
  private var generation = 0
  private var lower = 0.0
  private var upper = 0.0
  let limits: CMTimeRange
  var range: CMTimeRange
  var cursor: Double { didSet { setNeedsDisplay() } }
  var scrub: ((Double, Bool) -> Void)?

  init(asset: AVAsset, limits: CMTimeRange, range: CMTimeRange) {
    self.limits = limits
    self.range = range
    cursor = range.start.seconds
    generator = AVAssetImageGenerator(asset: asset)
    super.init(frame: .zero)
    backgroundColor = .black
    contentMode = .redraw
    generator.appliesPreferredTrackTransform = true
    generator.maximumSize = CGSize(width: 220, height: 220)
    generator.requestedTimeToleranceBefore = CMTime(value: 1, timescale: 5)
    generator.requestedTimeToleranceAfter = generator.requestedTimeToleranceBefore
    focus()
  }

  required init?(coder: NSCoder) { fatalError() }
  deinit { generator.cancelAllCGImageGeneration() }

  func focus() {
    let pad = max(2, range.duration.seconds * 0.3)
    lower = max(limits.start.seconds, range.start.seconds - pad)
    upper = min(limits.end.seconds, range.end.seconds + pad)
    generation += 1
    let token = generation
    generator.cancelAllCGImageGeneration()
    frames = Array(repeating: nil, count: frames.count)
    setNeedsDisplay()
    let times = frames.indices.map { i in
      NSValue(time: time(lower + (Double(i) + 0.5) * (upper - lower) / Double(frames.count)))
    }
    generator.generateCGImagesAsynchronously(forTimes: times) { [weak self] requested, image, _, _, _ in
      guard let image, let i = times.firstIndex(of: NSValue(time: requested)) else { return }
      DispatchQueue.main.async {
        guard let self, token == self.generation else { return }
        self.frames[i] = UIImage(cgImage: image)
        self.setNeedsDisplay()
      }
    }
  }

  private func time(_ seconds: Double) -> CMTime {
    CMTime(seconds: seconds, preferredTimescale: 60000)
  }

  private var width: CGFloat { max(1, bounds.width - 2 * inset) }
  private func x(_ seconds: Double) -> CGFloat {
    inset + width * CGFloat((seconds - lower) / (upper - lower))
  }

  override func draw(_ rect: CGRect) {
    let strip = CGRect(x: inset, y: 8, width: width, height: bounds.height - 16)
    let left = x(range.start.seconds), right = x(range.end.seconds)
    UIColor.darkGray.setFill()
    UIRectFill(strip)
    let cell = width / CGFloat(frames.count)
    for (i, frame) in frames.enumerated() {
      guard let frame else { continue }
      let box = CGRect(x: inset + CGFloat(i) * cell, y: 8, width: cell, height: strip.height)
      let scale = max(cell / frame.size.width, box.height / frame.size.height)
      let w = frame.size.width * scale, h = frame.size.height * scale
      let context = UIGraphicsGetCurrentContext()
      context?.saveGState()
      context?.clip(to: box)
      frame.draw(in: CGRect(x: box.midX - w/2, y: box.midY - h/2, width: w, height: h))
      context?.restoreGState()
    }
    UIColor.black.withAlphaComponent(0.65).setFill()
    UIRectFillUsingBlendMode(CGRect(x: inset, y: 8, width: left-inset, height: strip.height), .normal)
    UIRectFillUsingBlendMode(CGRect(x: right, y: 8, width: strip.maxX-right, height: strip.height), .normal)
    let accent = UIColor.systemYellow
    accent.setStroke()
    let border = UIBezierPath(rect: CGRect(x: left, y: 8, width: right-left, height: strip.height))
    border.lineWidth = 3
    border.stroke()
    for center in [left - 10, right + 10] {
      accent.setFill()
      UIBezierPath(roundedRect: CGRect(x: center-11, y: 6, width: 22, height: strip.height+4),
                   cornerRadius: 6).fill()
      UIColor.black.setFill()
      UIBezierPath(roundedRect: CGRect(x: center-1.5, y: bounds.midY-10, width: 3, height: 20),
                   cornerRadius: 1.5).fill()
    }
    UIColor.white.setFill()
    let position = x(min(range.end.seconds, max(cursor, range.start.seconds)))
    UIBezierPath(roundedRect: CGRect(x: position-1.5, y: 2, width: 3, height: bounds.height-4),
                 cornerRadius: 1.5).fill()
  }

  override func beginTracking(_ touch: UITouch, with event: UIEvent?) -> Bool {
    let point = touch.location(in: self).x
    let left = x(range.start.seconds), right = x(range.end.seconds)
    let margin = min(12, (right-left)/4)
    if point <= left + margin && point >= left - 34 {
      drag = .start
      offset = left - point
    } else if point >= right - margin && point <= right + 34 {
      drag = .end
      offset = right - point
    } else {
      drag = .cursor
      offset = 0
    }
    move(touch)
    return true
  }

  override func continueTracking(_ touch: UITouch, with event: UIEvent?) -> Bool {
    move(touch)
    return true
  }

  private func move(_ touch: UITouch) {
    let fraction = Double((touch.location(in: self).x + offset - inset) / width)
    let value = lower + min(1, max(0, fraction)) * (upper - lower)
    let minimum = CMTimeMinimum(range.duration, CMTime(value: 1, timescale: 10))
    switch drag {
    case .start:
      let start = CMTimeMaximum(limits.start, CMTimeMinimum(time(value), range.end - minimum))
      range = CMTimeRange(start: start, end: range.end)
      cursor = start.seconds
    case .end:
      let end = CMTimeMinimum(limits.end, CMTimeMaximum(time(value), range.start + minimum))
      range = CMTimeRange(start: range.start, end: end)
      cursor = end.seconds
    case .cursor:
      cursor = min(range.end.seconds, max(range.start.seconds, value))
    }
    scrub?(cursor, false)
  }

  override func endTracking(_ touch: UITouch?, with event: UIEvent?) {
    if let touch { move(touch) }
    scrub?(cursor, true)
    if (drag == .start && range.start.seconds <= lower + 0.01 && lower > limits.start.seconds)
      || (drag == .end && range.end.seconds >= upper - 0.01 && upper < limits.end.seconds) {
      focus()
    }
  }
}

private final class TrimEditor: UIViewController {
  private let strip: TrimStrip
  private let player: AVPlayer
  private let times = UIButton(type: .system)
  private let play = UIButton(type: .system)
  private var clock: Any?
  private var status: NSKeyValueObservation?
  private let apply: (CMTimeRange) -> Void
  private var seeking = false
  private var pendingSeek: (target: CMTime, tolerance: CMTime)?
  private var playAfterSeek = false

  init(batch: ExportBatch, clip: Int, apply: @escaping (CMTimeRange) -> Void) {
    let asset = AVURLAsset(url: batch.source)
    strip = TrimStrip(asset: asset, limits: batch.bounds, range: batch.ranges[clip])
    player = AVPlayer(playerItem: AVPlayerItem(asset: asset))
    self.apply = apply
    super.init(nibName: nil, bundle: nil)
    title = "Trim clip \(clip + 1)"
    navigationItem.leftBarButtonItem = UIBarButtonItem(barButtonSystemItem: .cancel,
      target: self, action: #selector(cancel))
    navigationItem.rightBarButtonItem = UIBarButtonItem(title: "Apply", style: .done,
      target: self, action: #selector(commit))
  }

  required init?(coder: NSCoder) { fatalError() }
  deinit { if let clock { player.removeTimeObserver(clock) } }

  override func viewDidLoad() {
    super.viewDidLoad()
    view.backgroundColor = .black
    let video = AVPlayerViewController()
    video.showsPlaybackControls = false
    video.allowsPictureInPicturePlayback = false
    video.player = player
    addChild(video)
    play.tintColor = .white
    play.addTarget(self, action: #selector(toggle), for: .touchUpInside)
    play.widthAnchor.constraint(equalToConstant: 44).isActive = true
    times.tintColor = .systemYellow
    times.titleLabel?.font = .monospacedDigitSystemFont(ofSize: 14, weight: .medium)
    times.titleLabel?.adjustsFontSizeToFitWidth = true
    times.accessibilityHint = "Enter start and end times"
    times.addTarget(self, action: #selector(enterTimes), for: .touchUpInside)
    let row = UIStackView(arrangedSubviews: [play, times])
    let stack = UIStackView(arrangedSubviews: [video.view, row, strip])
    stack.axis = .vertical
    stack.translatesAutoresizingMaskIntoConstraints = false
    view.addSubview(stack)
    let safe = view.safeAreaLayoutGuide
    NSLayoutConstraint.activate([
      stack.topAnchor.constraint(equalTo: safe.topAnchor),
      stack.bottomAnchor.constraint(equalTo: safe.bottomAnchor, constant: -6),
      stack.leadingAnchor.constraint(equalTo: safe.leadingAnchor, constant: 8),
      stack.trailingAnchor.constraint(equalTo: safe.trailingAnchor, constant: -8),
      row.heightAnchor.constraint(equalToConstant: 44),
      strip.heightAnchor.constraint(equalToConstant: 68),
    ])
    video.didMove(toParent: self)
    strip.scrub = { [weak self] seconds, exact in self?.seek(seconds, exact: exact) }
    clock = player.addPeriodicTimeObserver(forInterval: CMTime(value: 1, timescale: 30),
      queue: .main) { [weak self] time in
        guard let self, self.player.rate > 0, time.seconds.isFinite else { return }
        self.strip.cursor = time.seconds
      }
    status = player.observe(\.timeControlStatus, options: [.initial, .new]) { [weak self] _, _ in
      DispatchQueue.main.async {
        guard let self else { return }
        let paused = self.player.timeControlStatus == .paused
        self.play.setImage(UIImage(systemName: paused ? "play.fill" : "pause.fill"), for: .normal)
        self.play.accessibilityLabel = paused ? "Play selection" : "Pause"
      }
    }
    seek(strip.cursor, exact: true)
  }

  private func seek(_ seconds: Double, exact: Bool) {
    playAfterSeek = false
    player.pause()
    player.currentItem?.forwardPlaybackEndTime = .invalid
    let range = strip.range
    func label(_ value: Double) -> String {
      let ticks = Int((value * 100).rounded())
      return String(format: "%d:%02d.%02d", ticks / 6000, ticks / 100 % 60, ticks % 100)
    }
    times.setTitle("\(label(range.start.seconds))  –  \(label(range.end.seconds))   ·   \(String(format: "%.2fs", range.duration.seconds))", for: .normal)
    let target = min(seconds, max(range.start.seconds, range.end.seconds - 0.001))
    let tolerance = exact ? CMTime.zero : CMTime(value: 1, timescale: 15)
    pendingSeek = (CMTime(seconds: target, preferredTimescale: 60000), tolerance)
    if !seeking { seekLatest() }
  }

  // Let the decoder finish one frame, skipping superseded finger positions.
  private func seekLatest() {
    guard let request = pendingSeek else { return }
    pendingSeek = nil
    seeking = true
    player.seek(to: request.target, toleranceBefore: request.tolerance,
                toleranceAfter: request.tolerance) { [weak self] _ in
      DispatchQueue.main.async {
        guard let self else { return }
        self.seeking = false
        if self.pendingSeek != nil {
          self.seekLatest()
        } else if self.playAfterSeek {
          self.playAfterSeek = false
          self.toggle()
        }
      }
    }
  }

  @objc private func toggle() {
    if seeking { playAfterSeek.toggle(); return }
    if player.timeControlStatus != .paused { player.pause(); return }
    let range = strip.range
    player.currentItem?.forwardPlaybackEndTime = range.end
    if strip.cursor >= range.end.seconds - 0.05 || player.currentTime() >= range.end {
      strip.cursor = range.start.seconds
      player.seek(to: range.start, toleranceBefore: .zero, toleranceAfter: .zero)
    }
    player.play()
  }

  @objc private func cancel() {
    playAfterSeek = false
    player.pause()
    dismiss(animated: true)
  }

  @objc private func commit() {
    playAfterSeek = false
    player.pause()
    let selection = strip.range
    dismiss(animated: true) { [apply] in apply(selection) }
  }

  @objc private func enterTimes() {
    player.pause()
    let range = strip.range
    let bounds = strip.limits
    func seconds(_ time: CMTime) -> String {
      String(format: "%.3f", time.seconds)
    }
    let alert = UIAlertController(title: "Recording times",
      message: "Start and end in recording seconds\n\(seconds(bounds.start)) – \(seconds(bounds.end))",
      preferredStyle: .alert)
    for (label, time) in [("Start", range.start), ("End", range.end)] {
      alert.addTextField { field in
        let prefix = UILabel()
        prefix.text = label + "  "
        prefix.font = field.font
        prefix.sizeToFit()
        field.leftView = prefix
        field.leftViewMode = .always
        field.accessibilityLabel = label
        field.keyboardType = .decimalPad
        field.text = seconds(time)
      }
    }
    let apply = UIAlertAction(title: "Apply", style: .default) { [weak self, weak alert] _ in
      guard let self, let fields = alert?.textFields else { return }
      func time(_ field: UITextField, original: CMTime) -> CMTime? {
        guard let text = field.text else { return nil }
        if text == seconds(original) { return original }
        guard let value = Double(text.replacingOccurrences(of: ",", with: ".")),
              value.isFinite, value >= 0, value <= bounds.end.seconds + 0.0005 else { return nil }
        return CMTime(seconds: value, preferredTimescale: 60000)
      }
      guard let start = time(fields[0], original: range.start),
            let end = time(fields[1], original: range.end),
            end > start, start.seconds >= bounds.start.seconds - 0.0005 else {
        self.showTimingError("Enter times within the recording, with end after start.")
        return
      }
      let edit = CMTimeRange(start: start, end: end).intersection(bounds)
      guard edit.duration.seconds > 0 else {
        self.showTimingError("Choose a longer clip.")
        return
      }
      self.strip.range = edit
      self.strip.cursor = edit.start.seconds
      self.strip.focus()
      self.seek(edit.start.seconds, exact: true)
    }
    alert.addAction(UIAlertAction(title: "Cancel", style: .cancel))
    alert.addAction(apply)
    present(alert, animated: true)
  }

  private func showTimingError(_ message: String) {
    let alert = UIAlertController(title: "Could not edit clip", message: message, preferredStyle: .alert)
    alert.addAction(UIAlertAction(title: "OK", style: .default))
    present(alert, animated: true)
  }

}

private final class ClipPreview: UIViewController, UIPageViewControllerDataSource,
  UIPageViewControllerDelegate, UIGestureRecognizerDelegate
{
  private let batch: ExportBatch
  private var files: [URL] { batch.files }
  private var index: Int
  private let result: FlutterResult

  private let pager = UIPageViewController(transitionStyle: .scroll, navigationOrientation: .horizontal)
  private let controls = PlaybackBar()
  private var closing = false
  private var saved: Set<Int>
  private var saving = false

  init(batch: ExportBatch, start: Int, saved: Set<Int>, result: @escaping FlutterResult) {
    self.saved = saved
    self.batch = batch
    index = start
    self.result = result
    super.init(nibName: nil, bundle: nil)
    view.backgroundColor = .black
    navigationItem.rightBarButtonItem = UIBarButtonItem(
      barButtonSystemItem: .done, target: self, action: #selector(closePreview))
    controls.share.showsMenuAsPrimaryAction = true
    addChild(pager)
    let stack = UIStackView(arrangedSubviews: [pager.view, controls])
    stack.axis = .vertical
    stack.translatesAutoresizingMaskIntoConstraints = false
    view.addSubview(stack)
    let safe = view.safeAreaLayoutGuide
    NSLayoutConstraint.activate([
      stack.topAnchor.constraint(equalTo: safe.topAnchor),
      stack.bottomAnchor.constraint(equalTo: safe.bottomAnchor),
      stack.leadingAnchor.constraint(equalTo: safe.leadingAnchor),
      stack.trailingAnchor.constraint(equalTo: safe.trailingAnchor),
    ])
    pager.didMove(toParent: self)
    if batch.split {
      navigationItem.leftBarButtonItem = UIBarButtonItem(
        title: "Edit times", style: .plain, target: self, action: #selector(editTimes))
      let swipe = UISwipeGestureRecognizer(target: self, action: #selector(closePreview))
      swipe.direction = .down
      swipe.delegate = self
      pager.view.addGestureRecognizer(swipe)
    }
    if files.count > 1 { pager.dataSource = self }
    pager.delegate = self
    pager.setViewControllers([page(start)], direction: .forward, animated: false)
    updateTitle()
  }

  required init?(coder: NSCoder) { fatalError("Use init(files:start:result:)") }

  private func page(_ position: Int) -> AVPlayerViewController {
    let controller = AVPlayerViewController()
    controller.showsPlaybackControls = false
    controller.player = AVPlayer(url: files[position])
    controller.allowsPictureInPicturePlayback = false
    return controller
  }

  private func position(of controller: UIViewController) -> Int? {
    guard let asset = (controller as? AVPlayerViewController)?.player?.currentItem?.asset
      as? AVURLAsset else { return nil }
    return files.firstIndex(of: asset.url)
  }

  func pageViewController(
    _ pager: UIPageViewController, viewControllerBefore controller: UIViewController
  ) -> UIViewController? {
    guard let i = position(of: controller), i > 0 else { return nil }
    return page(i - 1)
  }

  func pageViewController(
    _ pager: UIPageViewController, viewControllerAfter controller: UIViewController
  ) -> UIViewController? {
    guard let i = position(of: controller), i + 1 < files.count else { return nil }
    return page(i + 1)
  }

  private func updateTitle() {
    updateShareMenu()
    title = files.count == 1 ? "Preview" : "Clip \(index + 1) of \(files.count)"
  }

  private var current: AVPlayer? {
    (pager.viewControllers?.first as? AVPlayerViewController)?.player
  }

  func playCurrent() {
    guard let current, !closing else { return }
    controls.attach(current)
    current.play()
  }

  func pageViewController(
    _ pager: UIPageViewController, didFinishAnimating finished: Bool,
    previousViewControllers previous: [UIViewController], transitionCompleted completed: Bool
  ) {
    guard !closing, completed, let visible = pager.viewControllers?.first, let next = position(of: visible) else {
      return
    }
    for case let old as AVPlayerViewController in previous {
      old.player?.pause()
      old.player?.seek(to: .zero)
    }
    index = next
    updateTitle()
    playCurrent()
  }

  // The pager's scroll view may begin a pan before the downward swipe resolves.
  func gestureRecognizer(
    _ gestureRecognizer: UIGestureRecognizer,
    shouldRecognizeSimultaneouslyWith other: UIGestureRecognizer
  ) -> Bool {
    other is UIPanGestureRecognizer
  }

  @objc private func editTimes() {
    guard !saving, !closing else { return }
    current?.pause()
    let clip = index
    let original = batch.ranges[clip]
    let editor = TrimEditor(batch: batch, clip: clip) { [weak self] edit in
      guard edit.start != original.start || edit.end != original.end else { return }
      self?.render(edit, clip: clip)
    }
    let navigation = UINavigationController(rootViewController: editor)
    navigation.overrideUserInterfaceStyle = .dark
    navigation.modalPresentationStyle = .fullScreen
    present(navigation, animated: true)
  }

  private func showTimingError(_ message: String) {
    let alert = UIAlertController(title: "Could not edit clip", message: message, preferredStyle: .alert)
    alert.addAction(UIAlertAction(title: "OK", style: .default))
    present(alert, animated: true)
  }

  private func render(_ edit: CMTimeRange, clip: Int) {
    saving = true
    view.isUserInteractionEnabled = false
    navigationItem.leftBarButtonItem?.isEnabled = false
    navigationItem.rightBarButtonItem?.isEnabled = false
    title = "Updating clip…"
    let file = files[clip]
    let source = batch.source
    DispatchQueue.global(qos: .userInitiated).async {
      let outcome = Result<Void, Error> {
        let asset = AVURLAsset(url: source, options: [AVURLAssetPreferPreciseDurationAndTimingKey: true])
        guard let video = asset.tracks(withMediaType: .video).first,
              let audio = asset.tracks(withMediaType: .audio).first else {
          throw problem("Could not reopen the original recording.")
        }
        let temp = file.deletingLastPathComponent().appendingPathComponent(UUID().uuidString + ".mov")
        defer { try? FileManager.default.removeItem(at: temp) }
        _ = try Conversion().export([edit], video, audio, temp, true) { _ in }
        _ = try FileManager.default.replaceItemAt(file, withItemAt: temp)
      }
      DispatchQueue.main.async {
        self.saving = false
        self.view.isUserInteractionEnabled = true
        self.navigationItem.leftBarButtonItem?.isEnabled = true
        self.navigationItem.rightBarButtonItem?.isEnabled = true
        switch outcome {
        case .success:
          self.batch.ranges[clip] = edit
          self.saved.remove(clip)
          self.controls.detach()
          self.pager.setViewControllers([self.page(clip)], direction: .forward, animated: false)
          self.playCurrent()
        case .failure(let error):
          self.showTimingError(error.localizedDescription)
        }
        self.updateTitle()
      }
    }
  }

  private func updateShareMenu() {
    let clip = index
    let alreadySaved = saved.contains(clip)
    controls.share.menu = UIMenu(children: [
      UIAction(title: alreadySaved ? "Saved to Photos" : "Save to Photos",
               image: UIImage(systemName: alreadySaved ? "checkmark" : "photo"),
               attributes: alreadySaved ? .disabled : []) { [weak self] _ in
        self?.saveToPhotos(clip)
      },
      UIAction(title: "Save to Files", image: UIImage(systemName: "folder")) { [weak self] _ in
        guard let self, self.index == clip else { return }
        self.current?.pause()
        let picker = UIDocumentPickerViewController(forExporting: [self.files[clip]], asCopy: true)
        self.present(picker, animated: true)
      },
      UIAction(title: "Share…", image: UIImage(systemName: "square.and.arrow.up")) { [weak self] _ in
        self?.shareClip(clip)
      },
    ])
  }

  private func saveToPhotos(_ clip: Int) {
    guard !saving, !closing, index == clip, !saved.contains(clip) else { return }
    saving = true
    current?.pause()
    controls.share.isEnabled = false
    navigationItem.rightBarButtonItem?.isEnabled = false
    saveVideosToPhotos([files[clip]]) { [weak self] message in
      guard let self else { return }
      self.saving = false
      self.controls.share.isEnabled = true
      self.navigationItem.rightBarButtonItem?.isEnabled = true
      if message == nil {
        self.saved.insert(clip)
        self.updateShareMenu()
      }
      let alert = UIAlertController(title: message == nil ? "Saved to Photos" : "Could not save",
                                    message: message ?? self.files[clip].lastPathComponent,
                                    preferredStyle: .alert)
      alert.addAction(UIAlertAction(title: "OK", style: .default))
      self.present(alert, animated: true)
    }
  }

  private func shareClip(_ clip: Int) {
    guard !closing, index == clip, presentedViewController == nil, let player = current else { return }
    let wasPlaying = player.timeControlStatus != .paused
    player.pause()
    let sheet = UIActivityViewController(activityItems: [files[clip]], applicationActivities: nil)
    sheet.popoverPresentationController?.sourceView = controls.share
    sheet.popoverPresentationController?.sourceRect = controls.share.bounds
    sheet.completionWithItemsHandler = { [weak self, weak player] activity, completed, _, _ in
      guard let self, !self.closing else { return }
      if completed && activity == .saveToCameraRoll {
        self.saved.insert(clip)
        self.updateShareMenu()
      }
      if wasPlaying, let player, self.current === player { player.play() }
    }
    present(sheet, animated: true)
  }

  @objc private func closePreview() {
    guard !closing, !saving else { return }
    closing = true
    current?.pause()
    controls.detach()
    navigationItem.rightBarButtonItem?.isEnabled = false
    dismiss(animated: true) { [result, index, saved, batch] in
      do {
        try AVAudioSession.sharedInstance().setActive(false, options: .notifyOthersOnDeactivation)
      } catch {
        NSLog("Could not release preview audio session: %@", error.localizedDescription)
      }
      result(["index": index, "saved": saved.sorted(), "count": batch.count, "seconds": batch.seconds])
    }
  }
}

private func temporary(_ ext: String) -> URL {
  FileManager.default.temporaryDirectory.appendingPathComponent("RallyCut-" + UUID().uuidString)
    .appendingPathExtension(ext)
}
private func failure(_ message: String) -> FlutterError {
  FlutterError(code: "video", message: message, details: nil)
}
private func problem(_ message: String) -> NSError {
  NSError(domain: "RallyCut", code: 1, userInfo: [NSLocalizedDescriptionKey: message])
}

private final class ExportBatch {
  let directory: URL
  let split: Bool
  let files: [URL]
  let source: URL
  let bounds: CMTimeRange
  var ranges: [CMTimeRange]
  var count: Int { ranges.count }
  var seconds: Double { ranges.reduce(0) { $0 + $1.duration.seconds } }

  init(directory: URL, split: Bool, files: [URL], source: URL, bounds: CMTimeRange, ranges: [CMTimeRange]) {
    self.directory = directory
    self.split = split
    self.files = files
    self.source = source
    self.bounds = bounds
    self.ranges = ranges
  }

  func remove() { try? FileManager.default.removeItem(at: directory) }
}

// All media work runs on a worker queue. Only small status messages cross to Dart.
private final class Conversion {
  private let flag = Progress(totalUnitCount: 1)
  var cancelled: Bool { flag.isCancelled }
  func cancel() { flag.cancel() }

  func run(
    _ url: URL, _ name: String, _ mode: Int32, _ args: [String: NSNumber],
    progress: (String, Double) -> Void
  ) throws -> ExportBatch {
    let asset = AVURLAsset(url: url, options: [AVURLAssetPreferPreciseDurationAndTimingKey: true])
    let duration = asset.duration.seconds
    guard duration.isFinite, duration > 0, let video = asset.tracks(withMediaType: .video).first,
      let audio = asset.tracks(withMediaType: .audio).first
    else {
      throw problem("Choose a playable tennis video with sound.")
    }
    let state = rc_new(mode, args["threshold"]?.doubleValue ?? 9, args["motion"]?.boolValue ?? true)
    defer { rc_free(state) }
    if let left = args["left"] {
      guard let top = args["top"], let width = args["width"], let height = args["height"],
        rc_court(state, left.doubleValue, top.doubleValue, width.doubleValue, height.doubleValue)
      else { throw problem("Choose a court area that fits inside the video.") }
    }
    func read(
      _ output: AVAssetReaderOutput, _ stage: String, _ consume: (CMSampleBuffer) throws -> Void
    ) throws {
      let reader = try AVAssetReader(asset: asset)
      guard reader.canAdd(output) else { throw problem("Unsupported recording format.") }
      reader.add(output)
      guard reader.startReading() else { throw reader.error ?? problem("Could not read video.") }
      defer { reader.cancelReading() }
      var last = -1
      while let sample = output.copyNextSampleBuffer() {
        if cancelled { throw CancellationError() }
        try autoreleasepool { try consume(sample) }
        let fraction = CMSampleBufferGetPresentationTimeStamp(sample).seconds / duration
        if fraction.isFinite && Int(fraction * 100) > last {
          last = Int(fraction * 100)
          progress(stage, min(1, max(0, fraction)))
        }
      }
      guard reader.status == .completed else { throw reader.error ?? problem("Reading failed.") }
    }
    let pcm = AVAssetReaderTrackOutput(
      track: audio,
      outputSettings: [
        AVFormatIDKey: kAudioFormatLinearPCM, AVSampleRateKey: 48000, AVNumberOfChannelsKey: 1,
        AVLinearPCMIsFloatKey: true, AVLinearPCMBitDepthKey: 32, AVLinearPCMIsNonInterleaved: false,
      ])
    var cursor = 0
    let zeros = [Float](repeating: 0, count: 4800)
    try read(pcm, "Finding hits") { sample in
      guard let block = CMSampleBufferGetDataBuffer(sample) else {
        throw problem("Unreadable audio.")
      }
      let timestamp = CMSampleBufferGetPresentationTimeStamp(sample).seconds
      guard timestamp.isFinite, timestamp >= -1, timestamp <= duration + 1 else {
        throw problem("Invalid audio timestamps.")
      }
      let start = Int((timestamp * 48000).rounded())
      while cursor < start {
        if cancelled { throw CancellationError() }
        let n = min(zeros.count, start - cursor)
        rc_audio(state, zeros, n)
        cursor += n
      }
      let count = CMBlockBufferGetDataLength(block) / 4
      let skip = min(count, cursor - start)
      if skip == count { return }
      var values = [Float](repeating: 0, count: count - skip)
      let code = values.withUnsafeMutableBytes {
        CMBlockBufferCopyDataBytes(
          block, atOffset: skip * 4, dataLength: $0.count, destination: $0.baseAddress!)
      }
      guard code == noErr else { throw problem("Audio conversion failed.") }
      rc_audio(state, values, values.count)
      cursor += values.count
    }
    guard cursor > 0 else { throw problem("The recording has no readable audio.") }
    if rc_prepare(state) {
      let output = AVAssetReaderVideoCompositionOutput(
        videoTracks: [video],
        videoSettings: [
          kCVPixelBufferPixelFormatTypeKey as String: kCVPixelFormatType_32BGRA
        ])
      let composition = AVMutableVideoComposition()
      composition.renderSize = CGSize(width: 320, height: 180)
      composition.frameDuration = CMTime(value: 1, timescale: 10)
      let instruction = AVMutableVideoCompositionInstruction()
      instruction.timeRange = CMTimeRange(start: .zero, duration: asset.duration)
      let layer = AVMutableVideoCompositionLayerInstruction(assetTrack: video)
      let t = video.preferredTransform
      let rect = CGRect(origin: .zero, size: video.naturalSize).applying(t)
      layer.setTransform(
        t.concatenating(CGAffineTransform(translationX: -rect.minX, y: -rect.minY))
          .concatenating(CGAffineTransform(scaleX: 320 / rect.width, y: 180 / rect.height)),
        at: .zero)
      instruction.layerInstructions = [layer]
      composition.instructions = [instruction]
      output.videoComposition = composition
      try read(output, "Checking movement") { sample in
        guard let image = CMSampleBufferGetImageBuffer(sample),
          CVPixelBufferGetWidth(image) == 320, CVPixelBufferGetHeight(image) == 180,
          CVPixelBufferLockBaseAddress(image, .readOnly) == kCVReturnSuccess
        else {
          throw problem("Video frame unavailable.")
        }
        defer { CVPixelBufferUnlockBaseAddress(image, .readOnly) }
        guard let base = CVPixelBufferGetBaseAddress(image) else {
          throw problem("Empty video frame.")
        }
        rc_frame(
          state, base.assumingMemoryBound(to: UInt8.self), CVPixelBufferGetBytesPerRow(image))
      }
    }
    let count = rc_finish(
      state, duration, args["hits"]?.intValue ?? 3, args["gap"]?.doubleValue ?? 4,
      args["before"]?.doubleValue ?? 2.5, args["after"]?.doubleValue ?? 2.5,
      args["bridge"]?.boolValue ?? true, args["strokes"]?.boolValue ?? true)
    guard count > 0 else {
      throw problem("No rallies found. Try Standard or Fast, or increase the hit gap.")
    }
    var ranges = [CMTimeRange]()
    for i in 0..<count {
      if cancelled { throw CancellationError() }
      let range = CMTimeRange(
        start: CMTime(seconds: rc_time(state, i, false), preferredTimescale: 60000),
        end: CMTime(seconds: rc_time(state, i, true), preferredTimescale: 60000)
      )
      .intersection(video.timeRange)
      guard range.duration.seconds > 0 else { continue }
      ranges.append(range)
    }
    guard !ranges.isEmpty else { throw problem("No playable rallies found.") }
    let split = args["split"]?.boolValue ?? false
    let precise = args["precise"]?.boolValue ?? false
    let directory = FileManager.default.temporaryDirectory
      .appendingPathComponent("RallyCut-" + UUID().uuidString, isDirectory: true)
    try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: false)
    var files = [URL]()
    let total = split ? ranges.count : 1
    do {
      for index in 0..<total {
        if cancelled { throw CancellationError() }
        let suffix = split ? String(format: "_%03d", index + 1) : "_combined"
        let file = directory.appendingPathComponent(name + suffix + ".mov")
        let stage = split ? "Exporting clip \(index + 1) of \(total)" :
          (precise ? "Re-encoding clips" : "Combining clips")
        progress(stage, Double(index) / Double(total))
        _ = try autoreleasepool {
          try export(split ? [ranges[index]] : ranges, video, audio, file, precise) { fraction in
            progress(stage, (Double(index) + fraction) / Double(total))
          }
        }
        files.append(file)
        progress(stage, Double(index + 1) / Double(total))
      }
    } catch {
      try? FileManager.default.removeItem(at: directory)
      throw error
    }
    return ExportBatch(directory: directory, split: split, files: files, source: url, bounds: video.timeRange, ranges: ranges)
  }

  func export(
    _ ranges: [CMTimeRange], _ video: AVAssetTrack, _ audio: AVAssetTrack,
    _ file: URL, _ precise: Bool, progress: (Double) -> Void
  ) throws -> Double {
    let timeline = AVMutableComposition()
    guard
      let v = timeline.addMutableTrack(
        withMediaType: .video, preferredTrackID: kCMPersistentTrackID_Invalid),
      let a = timeline.addMutableTrack(
        withMediaType: .audio, preferredTrackID: kCMPersistentTrackID_Invalid)
    else {
      throw problem("Cannot create output tracks.")
    }
    v.preferredTransform = video.preferredTransform
    for range in ranges {
      if cancelled { throw CancellationError() }
      let at = timeline.duration
      try v.insertTimeRange(range, of: video, at: at)
      let sound = range.intersection(audio.timeRange)
      if sound.duration.seconds > 0 {
        try a.insertTimeRange(sound, of: audio, at: at + (sound.start - range.start))
      }
    }
    guard
      let session = AVAssetExportSession(
        asset: timeline, presetName: precise ? AVAssetExportPresetHighestQuality : AVAssetExportPresetPassthrough),
      session.supportedFileTypes.contains(.mov)
    else {
      throw problem(precise ? "This recording cannot be re-encoded as a MOV." :
        "This recording requires re-encoding. Turn on Precise cuts and try again.")
    }
    session.outputURL = file
    session.outputFileType = .mov
    let done = DispatchSemaphore(value: 0)
    session.exportAsynchronously { done.signal() }
    while done.wait(timeout: .now() + 0.2) == .timedOut {
      if cancelled { session.cancelExport() }
      progress(Double(session.progress))
    }
    guard session.status == .completed, !cancelled else {
      throw session.error ?? problem("Export failed. Check available storage.")
    }
    return timeline.duration.seconds
  }
}
