    & "$clang++$cmd" -shared -fPIC -O2 -std=c++20 -o $libapp "$PSScriptRoot\src\unit1.cpp" "$PSScriptRoot\src\android_entry.cpp" -I "$PSScriptRoot\src" -I "$out\gen" -I "$Ccl\bindings\capi\include" -L $cclLib -lccl -llog -static-libstdc++
    if ($LASTEXITCODE) { throw "clang++ failed for $abi" }
