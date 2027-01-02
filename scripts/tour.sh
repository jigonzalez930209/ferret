#!/bin/sh
# Makes the video of the web page from the pictures that `tests/tour.rs` takes of Ferret.
# Needs ffmpeg and a graphics card, or what stands for one. Run from the root of the project.
set -eu
pictures=$(mktemp -d)
# A home of its own: nothing of whoever makes it is seen.
there=/tmp/ferret-tour
# Where Rust is, said before the home changes.
cargo_home=${CARGO_HOME:-$HOME/.cargo}
rustup_home=${RUSTUP_HOME:-$HOME/.rustup}
rm -rf "$there"
mkdir -p "$there"
cargo test --release -p ferret-app --test tour --no-run
HOME="$there" CARGO_HOME="$cargo_home" RUSTUP_HOME="$rustup_home" \
    LANG=C.UTF-8 FERRET_TOUR="$pictures" cargo test --release -p ferret-app --test tour
list="$pictures/list.txt"
for scene in \
    "1-preview|Your files, with a preview at the side" \
    "2-grid|Pictures in a grid" \
    "3-columns|Folder after folder, in columns" \
    "4-map|What takes the space, as a map" \
    "5-menu|Right click: what can be done with a file" \
    "6-palette|Every action, found by typing"; do
    name=${scene%%|*}
    printf '%s' "${scene#*|}" >"$pictures/$name.txt"
    ffmpeg -loglevel error -y -loop 1 -t 6 -i "$pictures/$name.png" -vf \
        "scale=1280:720,drawtext=textfile=$pictures/$name.txt:fontcolor=white:fontsize=30:box=1:boxcolor=black@0.75:boxborderw=14:x=(w-text_w)/2:y=h-90" \
        -r 10 -pix_fmt yuv420p -c:v libvpx-vp9 -b:v 0 -crf 40 "$pictures/$name.webm"
    echo "file '$pictures/$name.webm'" >>"$list"
done
ffmpeg -loglevel error -y -f concat -safe 0 -i "$list" -c copy docs/public/tour.webm
cp "$pictures/1-preview.png" docs/public/tour.png
echo "pictures in $pictures"
