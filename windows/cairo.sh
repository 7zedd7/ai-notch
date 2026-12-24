#!/bin/bash
# Builds what build.sh needs of cairo, once. TOOLS holds llvm-mingw in llvm/, the sources of cairo 1.18.4 and pixman 0.46.4
# in src/, and meson as meson/meson.sh. Without fonts and files: the notch needs neither.
set -eu
TOOLS=${TOOLS:-$HOME/.local/share/ai-notch-windows-tools}
HERE=$(cd "$(dirname "$0")" && pwd)
export PATH=$TOOLS/llvm/bin:$PATH PKG_CONFIG_LIBDIR=$TOOLS/lib/lib/pkgconfig
make_static() {
    local name=$1; shift
    "$TOOLS/meson/meson.sh" setup --wipe "$TOOLS/build/$name" "$TOOLS/src/$name" --cross-file "$HERE/cross.ini" \
        --prefix "$TOOLS/lib" --libdir lib --buildtype release --default-library static --wrap-mode nofallback \
        -Db_ndebug=true -Dc_args=-ffunction-sections "${@/%/=disabled}"
    "$TOOLS/meson/meson.sh" install -C "$TOOLS/build/$name"
}
mkdir -p "$TOOLS/build/pixman" "$TOOLS/build/cairo"
make_static pixman -Dtests -Ddemos -Dgtk -Dlibpng -Dopenmp
make_static cairo -Ddwrite -Dfontconfig -Dfreetype -Dpng -Dquartz -Dtee -Dxcb -Dxlib -Dzlib -Dtests -Dlzo -Dglib -Dspectre -Dsymbol-lookup
