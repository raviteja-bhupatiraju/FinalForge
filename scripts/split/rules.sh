#!/bin/bash
# Crate dependency direction check.  rules.sh [root]   (default: the repository root)
# Reads every Cargo.toml under <root> (skipping build output, the installer stage, dist, the component packages,
# samples and examples), and checks each crate listed in layers.toml: it may depend only on crates of the same or a
# lower layer, and on none of its `forbid` patterns.  Exit 1 with one `crate -> dependency (reason)` line each.
set -euo pipefail
set -f   # forbid patterns are globs for `case`-style matching, never expanded against file names
here=$(cd "$(dirname "$0")" && pwd)
root=${1:-$(cd "$here/../.." && pwd)}

pats=(); lay=(); forb=()
while IFS= read -r line; do
    line=${line%%#*}
    if [[ $line =~ ^\[(.+)\][[:space:]]*$ ]]; then pats+=("${BASH_REMATCH[1]}"); lay+=(""); forb+=("")
    elif [[ $line =~ ^layer[[:space:]]*=[[:space:]]*([0-9]+) ]]; then lay[${#pats[@]}-1]=${BASH_REMATCH[1]}
    elif [[ $line =~ ^forbid[[:space:]]*=[[:space:]]*\[(.*)\] ]]; then
        f=${BASH_REMATCH[1]}; f=${f//\"/}; f=${f//,/ }; forb[${#pats[@]}-1]=$f
    fi
done < "$here/layers.toml"

lookup() { # name -> index in pats, or empty
    local i
    for i in "${!pats[@]}"; do [[ $1 == ${pats[$i]} ]] && { echo "$i"; return 0; }; done
    return 0
}

manifest() { # file -> "name <pkg>" and "dep <name>" lines (a renamed dependency gives both its key and its package)
    awk '
        function dep_section(sec) { return sec ~ /^\[(target\.[^\]]*\.)?(dependencies|dev-dependencies|build-dependencies)\]$/ }
        /^[ \t]*\[/ { sec = $0; sub(/[ \t]*#.*$/, "", sec); gsub(/[ \t"]/, "", sec); cur = ""
                if (match(sec, /^\[(target\.[^\]]*\.)?(dependencies|dev-dependencies|build-dependencies)\.[A-Za-z0-9_-]+\]$/)) {
                    n = sec; sub(/^.*dependencies\./, "", n); sub(/\]$/, "", n); print "dep " n; cur = n; sec = "[dep-table]" }
                next }
        sec == "[package]" && /^[ \t]*name[ \t]*=/ { n = $0; sub(/^[^"]*"/, "", n); sub(/".*$/, "", n); print "name " n }
        sec == "[dep-table]" && /^[ \t]*package[ \t]*=/ { n = $0; sub(/^[^"]*"/, "", n); sub(/".*$/, "", n); print "dep " n }
        dep_section(sec) && /^[ \t]*"?[A-Za-z0-9_-]+"?[ \t]*(=|\.)/ {
            line = $0; n = line; sub(/^[ \t]*"?/, "", n); sub(/"?[ \t]*(=|\.).*$/, "", n); print "dep " n
            if (line ~ /package[ \t]*=[ \t]*"/) { p = line; sub(/^.*package[ \t]*=[ \t]*"/, "", p); sub(/".*$/, "", p); print "dep " p } }
    ' "$1"
}

bad=0
while IFS= read -r -d '' f; do
    mapfile -t rows < <(manifest "$f")
    name=; deps=()
    for r in "${rows[@]}"; do case $r in "name "*) name=${r#name } ;; "dep "*) deps+=("${r#dep }") ;; esac; done
    [ -n "$name" ] || continue
    ci=$(lookup "$name"); [ -n "$ci" ] || continue
    for d in "${deps[@]}"; do
        di=$(lookup "$d"); [ -n "$di" ] || continue
        for p in ${forb[$ci]}; do
            [[ $d == $p ]] && { echo "$name -> $d (forbidden: $p)"; bad=1; }
        done
        if [ "${lay[$di]}" -gt "${lay[$ci]}" ]; then echo "$name -> $d (layer ${lay[$di]} is above layer ${lay[$ci]})"; bad=1; fi
    done
done < <(find "$root" \( -name 'target*' -o -name .git -o -path '*/installer/stage' -o -path '*/dist' -o -path '*/dist-linux' -o -path '*/packages' -o -path '*/samples' -o -path '*/examples' -o -path '*/node_modules' \) -prune -o -name Cargo.toml -print0)

[ "$bad" = 0 ] && echo "no violations" || exit 1
