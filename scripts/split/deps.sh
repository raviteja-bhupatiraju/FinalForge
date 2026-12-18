#!/bin/bash
# Module-level dependency matrix of a crate's source tree.
#   deps.sh <src-dir> [--top]
# Prints "<from> <to> <count>" for every top-level module of <src-dir> that names `crate::<to>` (also in brace
# groups, `crate::{a, b::c}`), from != to, sorted by from, then count (desc), then to.  Comment lines are skipped.
# --top adds "inbound <module> <n>": the number of distinct modules that name each real module (0 = a leaf).
set -euo pipefail
src=${1:?usage: deps.sh <src-dir> [--top]}; top=${2:-}
src=${src%/}

modules=()
for e in "$src"/*; do
    b=$(basename "$e")
    if [ -d "$e" ]; then n=$b
    elif [[ "$b" == *.rs && "$b" != lib.rs && "$b" != main.rs ]]; then n=${b%.rs}
    else continue
    fi
    # `x.rs` beside a folder `x/` is one module
    [[ " ${modules[*]-} " == *" $n "* ]] || modules+=("$n")
done

refs() { # stdin: Rust text -> one referenced top-level module name per line
    perl -0777 -ne '
        s{^[ \t]*/\*.*?\*/}{}msg;   # only block comments that start a line: a "/*" inside a string must not eat code
        s{^[ \t]*//[^\n]*}{}mg;
        while (/crate::\{((?:[^{}]|\{[^{}]*\})*)\}/g) {
            my ($g, $d, $cur) = ($1, 0, "");
            for my $c (split //, $g) {
                if ($c eq "{") { $d++ } elsif ($c eq "}") { $d-- }
                if ($c eq "," && $d == 0) { print "$1\n" if $cur =~ /^\s*(?!self\b)([A-Za-z_]\w*)/; $cur = "" } else { $cur .= $c }
            }
            print "$1\n" if $cur =~ /^\s*(?!self\b)([A-Za-z_]\w*)/;
        }
        s/crate::\{(?:[^{}]|\{[^{}]*\})*\}//g;
        print "$1\n" while /crate::([A-Za-z_]\w*)/g;
    '
}

pairs=$(
    for m in "${modules[@]}"; do
        {
            [ -f "$src/$m.rs" ] && cat "$src/$m.rs"
            [ -d "$src/$m" ] && find "$src/$m" -name '*.rs' -print0 | xargs -0 -r cat
            true
        } | refs | awk -v from="$m" '$0 != from { c[$0]++ } END { for (t in c) print from, t, c[t] }'
    done | sort -k1,1 -k3,3nr -k2,2
)
printf '%s\n' "$pairs" | sed '/^$/d'

if [ "$top" = "--top" ]; then
    for m in "${modules[@]}"; do
        n=$(printf '%s\n' "$pairs" | awk -v t="$m" '$2 == t { n++ } END { print n + 0 }')
        echo "inbound $m $n"
    done
fi
