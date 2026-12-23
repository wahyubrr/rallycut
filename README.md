# RallyCut

RallyCut finds likely tennis rallies from sound and motion. It writes a Markdown
report and one combined MOV per recording. Detection is approximate. A loud
bounce or another court can trigger a clip.

## Choose a detection mode

Open **Detection and quality** in the app. All three modes use the recording's
audio. The same Rust engine runs in the app and the CLI.

| Mode | CLI | How it selects clips | When to use it |
| --- | --- | --- | --- |
| Standard | Default | Checks for court movement near likely hits. Can keep a single strong hit. | Practice, serves and short points |
| Fast | `--fast` | Groups likely hits using audio alone. | Quick scans with clean audio |
| Highlight | `--highlight` | Requires several hits in an exchange. Filters repeated bounces and checks for two separate stroke-like movements by default. | Longer rallies with less downtime |

**Smart Crop** is a separate export option for any mode. It changes framing
after selection. The three detectors work without downloaded models.

See the [detection guide](docs/detection.md) for the decision rules, settings,
a tested example, and advice for missed shots and unwanted downtime.

## iPhone and iPad

The [Flutter iOS app](apps/mobile/README.md) imports a recording from Photos
or Files, runs Standard, Fast or Highlight on the device, and exports a combined
MOV or separate clips. Preview individual clips, save to Photos or share the batch.
The app requires iOS 15 or later and a local Xcode build.

## macOS app

Open the macOS DMG and drag RallyCut onto Applications. Eject the disk
image and open RallyCut from Applications. For a local build, open
`bin/RallyCut.app` in Finder. Select **Choose Videos** or **Choose Folder**.
Use Command-click for multiple items or drop videos and folders together
into the window. Each new selection replaces the previous selection.
The appearance picker remembers **System**, **Light**, or **Dark**.
Select an export mode and click **Process**. Click **Open folder** after
processing to see the results. The default destination is an `output`
folder beside the selected recording or inside the selected directory.

The native SwiftUI window runs the bundled Rust engine locally. To rebuild
on macOS with Xcode command line tools, Cargo and the matching media tools
in `.ffmpeg/`, run `sh packaging/macos-app.sh --no-zip`. Omit `--no-zip` to also
create a ZIP in `bin/`. These local builds are ad hoc signed and have not been notarized.

## Use the standalone executable

On Apple Silicon, run the bundled Rust executable from the project folder.
You can also copy `bin/rallycut` elsewhere and run it directly.
The root `./rallycut` shell launcher prefers that binary when present.

```sh
./bin/rallycut -h
./bin/rallycut -i videos
./bin/rallycut -i match.mov -o clips --split
./bin/rallycut -i videos --fast --timestamp-only
./bin/rallycut -i match.mov -o precise --precise
```

- `-i` / `--input` accepts a file or directory. Repeat for multiple inputs.
  Directory scans include top-level MOV and MP4 files and skip combined exports.
- `-o` / `--output` selects a destination. By default each input folder gets
  its own `output/`. A recording named `match.mov` produces
  `output/match_combined.mov` and `output/active-points.md`. Existing videos
  are protected. Later reports get numbered filenames.
- `--split` puts individual clips in a folder per recording.
- `--timestamp-only` reports estimated times before keyframe alignment.
- `--fast` skips motion checks. Raise `--threshold` above 9 to filter more sounds.
- Default exports copy the first video and audio streams, expand cuts to
  keyframe groups and merge overlaps. `--precise` re-encodes to H.264
  (MPEG-4 fallback) and AAC. This may reduce quality or change HDR appearance.

## Highlight

Choose **Detection and quality → Detection → Highlight** to keep exchanges with at
least **3 detected hits**. Standard remains the default mode. Highlight
requires audio and checks movement in the selected court by default.
No AI model is required. Hits are estimates, so nearby players and
bounces can cause false positives.

```sh
bin/rallycut --highlight -i match.mov
bin/rallycut --highlight --hit-gap 2.5 --lead-in 1 --follow-through 1 -i match.mov
bin/rallycut --highlight --min-hits 6 --split -i videos
bin/rallycut --highlight --hit-gap 3 --strict-gap --timestamp-only -i match.mov
```

For less downtime, try the second command. It uses the default three hits,
a 2.5-second gap and one second of padding on each end. Leave movement
verification, stroke checks and missed-hit tolerance enabled.

- **Minimum hits** (`--min-hits`) accepts 3–30. Qualification uses the whole
  exchange, starting with its first detected hit.
- **Maximum hit gap** (`--hit-gap`) defaults to 4 seconds. Choose 2–8 seconds.
  Missed-hit tolerance can bridge up to 1.6 times this gap when the intervals
  on both sides match half the gap within 30%. Missing hits never count.
  Use `--strict-gap` to disable bridging.
- **Before first hit** and **After last hit** (`--lead-in`, `--follow-through`)
  each default to 2.5 seconds and accept 0–10 seconds. Padding is applied
  after qualification. Stream copy can expand or merge clips at keyframes.
- **Require two stroke-like movements** is on by default. Highlight checks
  short bursts of motion, changes in the width of a moving region and
  possible responses elsewhere on the court. Two separate bursts must
  coincide with estimated hits. Before grouping hits, Highlight filters runs
  of three or more soft, rhythmic impacts near one stationary player. This
  helps keep pre-serve bounces and taps from qualifying as highlights or
  joining separate points. A clear swing or a possible response from the
  other side protects a contact. Highlight also keeps a quiet sequence
  when a strong impact occurs within two seconds on each side. This check
  reuses the motion scan and needs no extra model. Padding can still show
  some serve preparation.
  Long runs of unsupported sounds at either end can be trimmed.
  Distant or subtle strokes may be missed. Turn this off with `--basic-motion`
  to keep only the basic movement check.
- Turn off **Verify player movement** with `--audio-only` to skip both checks. The Markdown report
  includes clip duration, estimated hit count and source timestamps.

## Hardware acceleration

The macOS app always requests hardware acceleration where supported.
The CLI retains `--cpu-only` for diagnostics.

- Default combined and split exports copy the original streams without
  re-encoding. Timestamp reports skip encoding entirely.
- RallyCut requests hardware decoding for video analysis and previews.
  Local AI builds use Core ML with CPU and Neural Engine support for
  player and TrackNet ball tracking. Each model can fall back to ONNX CPU.
- Precise cuts and Smart Crop try VideoToolbox H.264.
  The progress display identifies the encoder. If hardware fails, split
  exports keep completed files and retry the current clip on CPU. Combined
  exports re-encode the parts on CPU to keep their formats consistent,
  reusing the planned camera movements.

These settings apply to all three modes. The packaged
Windows and Linux builds currently use software encoding.

## Smart Crop

Smart Crop is off by default. Turn it on in the card below the video picker for combined or split exports. Choose Portrait (9:16) or Landscape (16:9) and set a fixed zoom from 1× to 3× (default 1×). In Combined mode, select **Crop full video without cutting rallies** to keep the entire recording.

```sh
./bin/rallycut -i match.mov --smart-crop portrait -o highlights
./bin/rallycut -i match.mov --smart-crop landscape --zoom 1.5 --crop-only -o full
```

Drag **Vertical position** to place the crop between the top (0%) and bottom (100%) of the recording. The midpoint (50%) centers the frame. **Reset** restores the court-based placement. Zoom in if the crop already spans the full height. The chosen height stays fixed during horizontal pans. In the CLI, add `--vertical 35` for a position 35% down the available range.

Enable **Ball Trail** (CLI `--ball-trail`) to draw a fading lime trail of the last half-second of detected ball positions in the still preview and exported video. This is off by default. The trail can disappear when the ball is obscured or blurred.

Use **Crop preview** to check framing before export. Press **Play** for up to five seconds of silent playback from the selected position, with automatic horizontal panning and fixed zoom and height. Pause and resume or replay the sample. Playback skips Ball Trail. Drag the position slider or change the orientation and zoom to refresh it. With multiple inputs, choose a preview source from the menu. Each folder previews its first recording. The preview estimates the pan from a short sample, so the exported framing can differ slightly.

At 1× the largest rectangle of the chosen shape fits inside the source. At 2× the crop keeps half that width and height. Allow extra width for panning by increasing zoom if the crop spans the whole frame. Output dimensions are rounded down to preserve the exact aspect ratio with even pixel counts.

RallyCut fixes the crop height, width and vertical position for each recording. It pans horizontally to follow estimated ball flight, bridging short gaps between sightings. When the net is visible, the camera measures movement on each side separately and looks ahead to frame the far-side return. It tries to keep both players in view when the crop is wide enough. If it loses the ball and cannot locate the receiver, it eases toward midcourt and the strongest player movement. At 1× on a matching aspect ratio, increase zoom to leave space for horizontal panning. A stationary camera works best. Other moving people can distract tracking, and high zoom can cut off players. Cropping adds an analysis pass and re-encodes video and audio. Leave Smart Crop and Precise cuts off for stream copy.

### Smart AI player tracking on Apple Silicon

In a local AI build, enable **Smart Crop** and choose **Player tracking → Smart AI**. Standard stays selected by default. For portrait footage exported as portrait, try 1.4× to leave room for a pan. The setting affects crop previews and video exports independently of rally detection.

The optional YOLO11n Pose model samples ten frames per second using a wide court view and a closer view of the far baseline. RallyCut compares wrist positions relative to the shoulders to estimate swing timing. It fills short gaps between consistent player sightings and uses the motion tracker when pose evidence is weak. The existing Rust ball detector remains the default. Distant players, occlusion, other people on court and non-baseline camera angles can cause misses. Processing takes longer and runs locally.

For a local build, place [yolo11n-pose.onnx](https://huggingface.co/unileon-robotics/YOLO11-ONNX/blob/main/yolo11n-pose.onnx) and the extracted [ONNX Runtime 1.22.0 Apple Silicon package](https://github.com/microsoft/onnxruntime/releases/tag/v1.22.0) under `models/`. The expected runtime directory is `models/onnxruntime-osx-arm64-1.22.0/`. The model is marked AGPL-3.0. Review its license before distributing AI-enabled builds. The default build excludes these optional assets.

```sh
sh packaging/macos-app.sh --player-ai --no-zip
bin/RallyCut.app/Contents/Helpers/rallycut -i match.mov --smart-crop portrait --zoom 1.4 --player-ai
```

### Optional TrackNet ball tracking

In an Apple Silicon build with **TrackNet ball tracking**, enable Smart Crop and switch on TrackNet. It works independently of the player tracking mode. Enable **Ball Trail** separately for a visible path in the still preview and exported video. Playback uses the ball path for camera movement and hides the trail. Full-width crops cannot pan.

This local model was converted from [TrackNet tennis weights](https://github.com/yastrebksv/TrackNet). Five times per second it analyzes three consecutive frames from the 20 fps court view. RallyCut rejects ambiguous heatmaps, checks consecutive positions for consistent flight and interpolates between accepted samples. The original motion and color tracker can still supply observations. Fast shots, occlusions, shots above the analysis strip or multiple balls can cause errors. Expect substantially slower previews and exports.

The local build expects the converted `models/tracknet-ball.onnx` alongside the pose model and runtime. Its input is `frames` (1×9×216×384, normalized BGR, newest frame first). Its output is `heatmap` (1×216×384), the maximum logit for classes 220 and 242 minus the maximum for 0, 56, 91 and 101. A full 256-class checkpoint cannot be substituted directly. Weights and runtime are excluded from Git.

```sh
sh packaging/macos-app.sh --tracknet --no-zip
bin/RallyCut.app/Contents/Helpers/rallycut -i match.mov --smart-crop portrait --zoom 1.4 --player-ai --tracknet --ball-trail
```

## Motion detection

The desktop adapter streams one video pass at 10 frames per second. For each
possible strike, the core checks up to five frames spaced 200 ms apart.
It requires movement in the same local area across consecutive intervals.
Strong movement can confirm quieter hits. Fast and Highlight with `--audio-only`
skip this check.

All three modes look for a new serve after a lull. Standard and motion-enabled
Highlight look for a strong impact as a player reaches upward from a planted
stance and settles back down. Fast and audio-only Highlight use a louder
impact after a pause and a change in rhythm. Weak preparation sounds can be
trimmed before the serve. Highlight checks the minimum hit count separately
for each attempt, so two short serves may both disappear from a highlight
reel. Use Standard to keep individual serves. The selected padding and nearby
keyframes can still leave some preparation time in the export.

Walking inside the selected area can still trigger clips, and distant or
subtle swings may be missed. The default area spans roughly 4–96% of frame width and 36–85% of frame height.
To narrow the area, pass left, top, width and height as percentages of the
displayed frame. For example, to check the center 80% of the width and the
bottom half of the frame, run

```sh
./rallycut -i match.mov --court 10,50,80,50
```

The Rust core converts RGB to grayscale and raises the pixel difference
threshold when the background is noisy. A full video pass can be slower
than seeking for sparse strikes. Use `--fast` to skip video analysis.

## Build from source

Use a current stable Rust toolchain with Cargo. Run these commands on the
target OS and architecture. The normal build uses FFmpeg and FFprobe from
the project's `.ffmpeg/` folder or PATH.

```sh
cargo build --locked --release -p rallycut-cli
./target/release/rallycut --help
```

To produce one executable, place matching ffmpeg and ffprobe binaries
(with .exe on Windows) and their required shared libraries in `.ffmpeg/`.
Prefer self-contained media tools. Only use trusted files you can redistribute.

```sh
cargo build --locked --release -p rallycut-cli --features bundle
mkdir -p bin
cp target/release/rallycut bin/rallycut
```

On Windows the build produces `target/release/rallycut.exe`. Bundled builds
extract media tools into a temporary directory for each processing run.
Help and version commands skip extraction. The temporary directory is cleaned
up on normal exit. Review third-party licenses, signing and notarization before
publishing. The local build is for development.

## Workspace

- `rallycut-core` accepts 48 kHz mono PCM chunks and 320 × 180
  RGB24 frames. It computes spectral energy, adaptive peaks, motion scores and
  rally boundaries without filesystem, CLI or FFmpeg dependencies.
- `rallycut-ffmpeg` supplies desktop decoding, keyframe alignment and exports.
- `rallycut-cli` handles arguments, directories and Markdown output.

The iOS app uses a Swift adapter and a Rust static library in `apps/mobile/engine`.

## Windows and Linux desktop preview

The Rust desktop UI for Windows and Linux uses egui and the same processing
engine as the Mac app. The packages are designed for x64 Windows and Linux
desktops with OpenGL and a desktop file picker. Linux builds target Ubuntu
22.04 or newer with X11 or Wayland and an XDG desktop portal.

On Windows, run the **windows-x64-setup.exe** installer to install RallyCut
for your account, with a Start menu entry and an optional desktop shortcut.
Remove it from Windows Settings under Installed apps.

For portable builds, extract the complete archive. Keep both executables together. Start
`RallyCut-Desktop.exe` on Windows or `./RallyCut-Desktop` on Linux.
The sibling `rallycut` executable runs the engine and contains FFmpeg and
FFprobe. Use it directly for command line processing.

### Build with GitHub Actions

In **Actions → Windows and Linux desktop**, choose **Run workflow**.
The workflow also starts on pushes to main that change the desktop app,
engine or workflow. The two media jobs compile FFmpeg from source on Linux,
using MinGW for the Windows tools. The desktop jobs build on the target OS,
process a synthetic video, and upload the following workflow artifacts.

| Artifact | Contents |
| --- | --- |
| RallyCut-v0.3.0-windows-x64-setup.exe | Windows installer built with Inno Setup 6 |
| RallyCut-v0.3.0-windows-x64.zip | Windows desktop app and CLI |
| RallyCut-v0.3.0-linux-x64.tar.gz | Linux desktop app and CLI |

The Windows job tests silent installation and removal. The SHA-256
checksum for each archive appears in the workflow run summary.
The workflow does not publish releases. Preview builds include FFmpeg source,
its build script and LGPL license. They use the MPEG-4 Part 2 encoder for
precise cuts. Review notices and licenses for all dependencies before distribution.

### Build locally

With Rust and the matching FFmpeg tools in `.ffmpeg/`, run these commands
from the repository root. On Linux, install the development packages listed
in the desktop workflow first.

```sh
cargo build --locked --release -p rallycut-cli --features bundle
cargo build --release --manifest-path apps/desktop/Cargo.toml
```

Copy `target/release/rallycut` and
`apps/desktop/target/release/rallycut-desktop` into one folder. Both filenames
end in .exe on Windows. Launch the desktop executable from that folder.

## Check for updates

Open **About RallyCut** on macOS or **About** on Windows and Linux.
Choose **Stable** for published stable builds or **Stable + beta** to
include GitHub prereleases, then click **Check for Updates**. The check
shows the latest compatible version, release notes and a GitHub link.
When a newer release has a signature, choose **Download, Install and Restart**.
Finish processing first. The installer verifies the archive and engine version
before closing the app. Use the GitHub link for manual installs or unsigned
releases. Installation requires a writable directory and the original app name.
The first upgrade from a version without this feature must be installed manually.

The updater restores the previous files if replacement fails or the new
process exits within three seconds. It cannot detect later crashes or recover
automatically from power loss. If restoration fails, look for the previous
files in the hidden .rallycut-update-*/previous directory next to the app.


**Check GitHub on startup** is off by default. Enabling it checks once per
launch and shows a notice when a newer compatible release is available.
Checks request release metadata from GitHub. Recordings, filenames and
detection results stay on the device.

For private releases, set `RALLYCUT_GITHUB_TOKEN` to a fine-grained token
with read access to Contents for `wahyubrr/rallycut`. When this variable
is unset on macOS, RallyCut automatically uses the active github.com login
from Homebrew's GitHub CLI (`gh auth login`). The updater uses the same
credentials to fetch the archive and its signature. Set the variable to an
empty string to force anonymous access.

The CLI exposes the same information as JSON with `rallycut --check-updates`
or `rallycut --check-updates --beta`. The checker examines the 100 most
recent releases, ignores drafts, and compares semantic version tags such as
`v0.3.0`. Attach a matching ZIP, DMG or tar.gz to the GitHub release with
the OS and architecture in its name, such as `RallyCut-v0.3.0-macos-arm64.zip`,
`RallyCut-v0.3.0-windows-x64.zip` or `RallyCut-v0.3.0-linux-x64.tar.gz`.
CI artifacts alone are not visible to the updater.

### Sign a release

The app pins the Ed25519 public key in `crates/rallycut-cli/release.pub`.
Back up `.rallycut-keys/release.pk8` securely outside the checkout. Do not
commit or upload it. Only the release owner needs the private key. A new
identity requires a manual migration for existing installations.

1. Match the workspace, desktop and macOS versions. Build the macOS app and
   run `packaging/prepare-macos-release.sh` on the signing machine. It creates
   the versioned ZIP, detached signature, DMG and SHA256SUMS. Finder must
   be running for the disk image layout. Allow Terminal to control Finder
   if prompted. Use `SKIP_DMG=1` for an archive-only build.
2. Download the matching desktop archives from trusted CI builds. Keep
   the archive names and internal directories unchanged. Sign the final
   files locally from the project root, for example

   ```sh
   cargo run --locked -p rallycut-cli --example sign-update -- \
     bin/releases/v0.3.0/RallyCut-v0.3.0-windows-x64.zip \
     bin/releases/v0.3.0/RallyCut-v0.3.0-linux-x64.tar.gz
   ```

3. Upload the DMG and Windows setup EXE for manual installation.
   Attach each archive and its matching .sig to the same GitHub release
   tagged vMAJOR.MINOR.PATCH. The raw signature covers the exact filename,
   a newline and the binary SHA-256 digest. Renaming or modifying an archive
   invalidates the signature. A checksum by itself cannot authorize installation.
