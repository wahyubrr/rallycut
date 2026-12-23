# RallyCut for iOS

This Flutter app runs the shared Rust tennis detector on iPhone and iPad.
It accepts one video with audio from Photos or Files and exports one combined
QuickTime MOV or separate MOV files. No server, model download or FFmpeg installation is needed
on the device.

## Run on an iPhone

Use a Mac with Xcode, Flutter with Dart 3.14.3 or later, and stable Rust
installed through rustup. From the repository root run

```sh
cd apps/mobile
rustup target add aarch64-apple-ios
flutter pub get
open ios/Runner.xcworkspace
```

In Xcode, choose the **Runner** target and select your team under
**Signing & Capabilities**. Change the bundle identifier if your team
cannot register `com.wahyubrr.rallycut`. Connect a trusted iOS 15 or newer
device, select it as the destination and press Run. Xcode builds the Rust
library automatically via `ios/build-engine.sh`. For release performance
on an already configured device, use `flutter run --release`.

For an Apple Silicon simulator install `aarch64-apple-ios-sim` with rustup.
Intel simulator builds need `x86_64-apple-ios`. Install both if Xcode
requests a universal simulator build.

## Convert a recording

On first launch, **Highlight** and **Separate clips** are selected. Changes to detection, quality and export settings are saved automatically across launches.

1. Select **Photos** or **Files**. An iCloud recording may need to finish
   downloading before processing begins.
2. Choose **Standard** for general play, **Fast** for audio-only detection,
   or **Highlight** for exchanges with multiple hits.
3. Under **Export**, choose **Combined** for one MOV or select **Separate clips**
   for numbered files such as `match_001.mov` and `match_002.mov`.
4. Tap **Create highlights**. Keep the app in the foreground. The progress
   indicator restarts for each stage. Cancel stops the current conversion.
   When **Export complete** appears, review the clip count, duration and MOV
   file count, then tap **Done** to scroll to the latest export.
5. Open **Preview** on any clip. The controls below the video let you play
   or pause, skip 10 seconds in either direction, drag the timeline, mute
   audio or tap the share icon for the current video. Choose **Save to Photos**,
   **Save to Files** or **Share…** to open the iOS share sheet. Playback uses media volume even when the
   iPhone is in Silent Mode. For separate clips, swipe left for the next
   clip or right for the previous one. Swipe down or tap **Done** to close
   the preview and keep the last viewed clip selected for sharing or saving.
6. In **Separate clips**, tap **Edit times** in Preview. Drag the yellow
   handles to trim or extend the clip. Release at an edge to reveal more
   footage. Drag inside the selection to scrub, or tap play to review it.
   Tap the timestamps to enter exact recording times in seconds. Tap **Apply**
   to re-encode just this clip with precise cuts. You can extend or shorten
   it again. Saving an edited clip creates a new copy in Photos.
7. Choose **Save to Photos** for a
   permanent copy or **Share** to use Save to Files. **Share all** and
   **Save all to Photos** handle the full batch. If you saved individual
   clips through RallyCut, **Save remaining to Photos** skips those files
   in the current export. Save before choosing
   another video, converting again or leaving the app. Working copies are
   temporary and can be removed by iOS.

## Highlight controls

Highlight uses the same defaults and ranges as the Mac app.

| Setting | Default | Effect |
|---|---|---|
| Minimum hits per rally | 3 | Require 3–30 detected hits in an exchange. |
| Maximum hit gap | 4 s | Choose 2–8 seconds between hits. |
| Before first hit | 2.5 s | Keep 0–10 seconds of preparation. |
| After last hit | 2.5 s | Keep 0–10 seconds of follow-through. |
| Allow missed hits | On | Bridge a longer gap if the surrounding rhythm matches. |
| Verify player movement | On | Turn off for sound-only Highlight detection. |
| Require two stroke-like movements | On | Check swings and filter repeated bounces when movement verification is on. |

Time sliders move in half-second steps. For the previous tighter iOS edit,
select a 2.5-second maximum gap and 1 second on each side.

Open **Detection and quality** to adjust the detection threshold (3–25,
default 9) and enable **Precise cuts**. For motion-based detection, enter
the optional court area as left, top, width and height percentages of the
displayed frame. For example, `10, 50, 80, 50` selects the middle 80% of
the bottom half. Leave it empty to use the default area.

## Implementation and limits

Flutter handles settings and status. Swift uses AVFoundation to read mono
48 kHz audio and, for movement checks, a 320 × 180 rendered view at 10 fps.
The Rust bridge in `engine/` keeps a nine-frame grayscale window and sends
movement evidence to `rallycut-core`. Video frames stay on the native side
of the Flutter channel.

Each MOV preserves the source orientation. By default AVFoundation
uses passthrough to avoid re-encoding. Precise cuts requests a high-quality
re-encode, which takes longer and can change video and audio quality. Unsupported tracks can cause an export error. Timing
can differ from desktop stream copy because the two media frameworks sample
frames and handle edit boundaries differently. Leave enough free space for
the input copy and output. Camera roll access for saving is add-only.

## Verify changes

From this directory run

```sh
cargo test --locked --manifest-path engine/Cargo.toml
flutter analyze
flutter test
flutter build ios --release --no-codesign
```

The Flutter test mocks the native media channel. On a phone, check a rotated
portrait recording and a landscape recording with sound. Try all three modes,
cancel an export, then verify orientation, audio sync across cuts, and playback
of the saved copy in Photos or Files.
