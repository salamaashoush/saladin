#!/bin/sh
# contact.sh <outdir>: labelled sheets from the images sheet.py wrote there
set -e
here=$(cd "$(dirname "$0")" && pwd); cd "$1"
for f in s_*_full.png; do
  n=${f#s_}; n=${n%_full.png}; l=$here/layers/$n
  magick "$f" -resize 768x \
    \( \( "${l}_albedo_height.png" -alpha off \) \( "${l}_albedo_height.png" -alpha extract \) \
       \( "${l}_normal_rough_ao.png" -alpha off -channel B -evaluate set 100% +channel \) \
       \( "${l}_normal_rough_ao.png" -alpha extract \) -resize 192x +append \) -append "c_$n.png"
done
sheet() { out=$1; shift; magick montage -background '#222' -fill white -font "$here/../../assets/fonts/FiraSans-Bold.ttf" -pointsize 28 -label '%t' "$@" -tile 4x3 -geometry +10+10 "$out"; }
sheet contact_sheet.png c_*.png
sheet tiling_sheet.png s_*_tiled.png
sheet gamescale_sheet.png s_*_game.png
rm -f c_*.png
