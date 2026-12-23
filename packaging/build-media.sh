#!/usr/bin/env bash
# Run on Ubuntu for both native Linux and MinGW Windows targets.
set -euo pipefail
target=${1:?expected linux or windows}
case "$target" in
    linux) platform=(); suffix='' ;;
    windows) platform=(--enable-cross-compile --target-os=mingw32 --arch=x86_64 --cross-prefix=x86_64-w64-mingw32- --extra-ldflags=-static); suffix=.exe ;;
    *) exit 2 ;;
esac
root=$PWD
out=$root/build/media-$target
mkdir -p "$out"
source_dir=$(mktemp -d)
trap 'rm -rf "$source_dir"' EXIT
git clone --depth 1 --branch n7.1.6 https://github.com/FFmpeg/FFmpeg.git "$source_dir/ffmpeg"
cd "$source_dir/ffmpeg"
git rev-parse HEAD > "$out/ffmpeg-commit.txt"
git archive --format=tar.gz --prefix=ffmpeg/ -o "$out/ffmpeg-source.tar.gz" HEAD
cp COPYING.LGPLv2.1 "$out/FFmpeg-LICENSE.txt"
# No external codec libraries. Keep the native MPEG-4/AAC precise export path.
./configure "${platform[@]}" --disable-autodetect --disable-debug --disable-doc \
    --disable-network --disable-ffplay --disable-shared --enable-static \
    --disable-everything --enable-ffmpeg --enable-ffprobe \
    --enable-protocol=file,pipe --enable-demuxer=mov,concat \
    --enable-muxer=mov,mp4,rawvideo,f32le,pcm_f32le \
    --enable-decoder=h264,hevc,mpeg4,mjpeg,prores,av1,vp9,aac,alac,mp3,mp3float,ac3,opus,pcm_s16le,pcm_s16be,pcm_s24le,pcm_s24be,pcm_f32le \
    --enable-encoder=rawvideo,pcm_f32le,mpeg4,aac \
    --enable-parser=h264,hevc,mpeg4video,aac,mpegaudio,ac3,opus,av1,vp9 \
    --enable-bsf=noise,aac_adtstoasc,h264_mp4toannexb,hevc_mp4toannexb,extract_extradata \
    --enable-filter=sendcmd,drawbox,crop,setsar,scale,format,fps,aresample,aformat,transpose,hflip,vflip,rotate,trim,atrim,null,anull,buffer,buffersink,abuffer,abuffersink
make -j"$(nproc)" "ffmpeg$suffix" "ffprobe$suffix"
cp "ffmpeg$suffix" "ffprobe$suffix" "$out/"
cp "$root/packaging/build-media.sh" "$out/"
