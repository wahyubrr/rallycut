# RallyCut

RallyCut finds likely tennis rallies from sound and motion. It writes a Markdown
report and one combined MOV per recording. Detection is approximate. A loud
bounce or another court can trigger a clip.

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
in `.ffmpeg/`, run `./packaging/macos-app.sh`. It creates the app and ZIP in
`bin/`. These local builds are ad hoc signed and have not been notarized.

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

## Motion detection

The desktop adapter streams one video pass at 10 frames per second. For each
possible strike, the core checks up to five frames spaced 200 ms apart.
It requires movement in the same local area across consecutive intervals.
Strong movement can confirm quieter hits. Sound alone cannot qualify a hit
unless you select Fast mode. This is a motion check, not player tracking.
Walking inside the selected area can still trigger clips, and distant or
subtle swings may be missed. The
default area spans roughly 4–96% of frame width and 36–85% of frame height.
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

The core is ready for native adapters. Swift and Kotlin bindings are pending.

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
| RallyCut-v0.2.0-windows-x64-setup.exe | Windows installer built with Inno Setup 6 |
| RallyCut-v0.2.0-windows-x64.zip | Windows desktop app and CLI |
| RallyCut-v0.2.0-linux-x64.tar.gz | Linux desktop app and CLI |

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
Only a request for public release metadata is sent. Recordings, filenames
and detection results stay on the device.

The CLI exposes the same information as JSON with `rallycut --check-updates`
or `rallycut --check-updates --beta`. The checker examines the 100 most
recent releases, ignores drafts, and compares semantic version tags such as
`v0.2.0`. Attach a matching ZIP, DMG or tar.gz to the GitHub release with
the OS and architecture in its name, such as `RallyCut-v0.2.0-macos-arm64.zip`,
`RallyCut-v0.2.0-windows-x64.zip` or `RallyCut-v0.2.0-linux-x64.tar.gz`.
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
     bin/releases/v0.2.0/RallyCut-v0.2.0-windows-x64.zip \
     bin/releases/v0.2.0/RallyCut-v0.2.0-linux-x64.tar.gz
   ```

3. Upload the DMG and Windows setup EXE for manual installation.
   Attach each archive and its matching .sig to the same GitHub release
   tagged vMAJOR.MINOR.PATCH. The raw signature covers the exact filename,
   a newline and the binary SHA-256 digest. Renaming or modifying an archive
   invalidates the signature. A checksum by itself cannot authorize installation.
