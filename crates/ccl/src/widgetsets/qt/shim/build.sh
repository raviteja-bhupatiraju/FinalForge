#!/bin/sh
# Builds the Qt shim (libccl_qtshim) next to its sources: needs Qt 6 development files.
#   QT_PREFIX=~/Qt/6.8.3/gcc_64 ./build.sh   (a user-space Qt: pip install --user aqtinstall;
#                                            aqt install-qt linux desktop 6.8.3 linux_gcc_64 -O ~/Qt)
#   ./build.sh                               (Qt 6 from the system: qt6-base-dev / brew install qt)
# The result is build/libccl_qtshim.so (.dylib on macOS); the Rust side finds it there in a
# development tree, or set CCL_QT_SHIM.
set -e
here=$(cd "$(dirname "$0")" && pwd)
prefix=${QT_PREFIX:+-DCMAKE_PREFIX_PATH=$QT_PREFIX}
cmake -S "$here" -B "$here/build" -DCMAKE_BUILD_TYPE=Release $prefix
cmake --build "$here/build" -j
ls -l "$here/build"/*ccl_qtshim*
