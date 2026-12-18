#!/bin/sh
# Builds hello against the CCL C library (libccl.a), which is built from
# ../../capi as a static library (crate-type staticlib; rustc's
# `--print native-static-libs` names the system libraries to link).
# CCL_LIB is the folder with libccl.a (default ../../capi/target/release)
# and CCL_NATIVE_LIBS those libraries.  Final Forge does all this itself for
# the Go projects it makes.
set -e
here=$(cd "$(dirname "$0")" && pwd)
lib=${CCL_LIB:-$here/../../capi/target/release}
native=${CCL_NATIVE_LIBS:--ldl -lgcc_s -lutil -lrt -lpthread -lm -lc}
CGO_ENABLED=1 CGO_LDFLAGS="$lib/libccl.a $native" go build -o "$here/hello" "$here"
