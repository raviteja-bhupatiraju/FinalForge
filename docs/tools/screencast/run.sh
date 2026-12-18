#!/bin/bash
# Screencasts of Final Forge and Craw.  Runs on the build server dn1; outputs are copied back to docs/screencast/out/<series>/.
#
#   run.sh <series> list
#   run.sh <series> chapter NN [NN,NN..]  [--force]    record one chapter (or several): audio cache + that chapter only
#   run.sh <series> all [--force]                      every chapter that changed, then the combined MP4 with chapter markers
#   run.sh <series> synth [NN|all]                     narration only (durations; fills the cache)
#   run.sh <series> captions NN | remix NN             captions / new audio on the last capture, same timing
#   run.sh <series> dry NN                             run the steps fast without recording (checks targets and waits)
#   run.sh <series> probe                              start the IDE on the private display, print its UI tree, keep a screenshot
#   run.sh <series> lint [NN|all]                      narration linter (also run before synth and record; --no-lint skips)
#   run.sh <series> status                             each planned chapter: script, lint, rendered/stale, duration
#   run.sh <series> verify [--list|--chapters|--tagged|--headings]   verify-coverage: every feature in features.toml tagged by a `feature:` step? (local)
#   run.sh <series> features                           regenerate <series>/FEATURES.md from features.toml (local)
#   run.sh <series> plan                               regenerate <series>/COVERAGE.md from plan.toml (local)
#   run.sh <series> <mode> ... --bg                    start on dn1 in the background (nohup, log file) and return at once
#   run.sh <series> log                                tail the log of the last run of the series; copies the outputs when it has finished
#   run.sh spelling                                    US-spelling check of docs/tools/screencast and docs/screencast (local)
#   run.sh setup                                       install Kokoro, fonts and the IDE build tooling check on dn1 (once)
# <series> is `ide` or `craw`.  DN1=host to use another server; SC_HOME=remote work folder (default ~/screencast).
set -euo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
REPO=$(cd "$HERE/../../.." && pwd)
DN1=${DN1:-dn1}
RSC=${SC_HOME:-screencast}
PY="\$HOME/screencast-venv/bin/python"

# One multiplexed ssh connection per author (a shared server drops new connections when many authors open them at once),
# and a retry (with growing waits) when the connection itself fails (ssh exit 255): never when the remote command fails.
CM="/tmp/sc-cm-$(printf %s "$RSC" | md5sum | cut -c1-8)-%C"
SSHO=(-o ControlMaster=auto -o "ControlPath=$CM" -o ControlPersist=15m -o ConnectTimeout=60 -o ServerAliveInterval=30)
retry_net() {
  local n=0 rc
  while :; do
    rc=0; "$@" || rc=$?
    [ "$rc" -ne 255 ] && return "$rc"
    n=$((n + 1)); [ "$n" -ge 10 ] && return "$rc"
    echo "run.sh: connection to $DN1 failed (try $n of 10), waiting $((n * 15)) s" >&2; sleep $((n * 15))
  done
}
rssh() { retry_net ssh "${SSHO[@]}" "$@"; }
rrsync() { retry_net rsync -e "ssh ${SSHO[*]}" "$@"; }

if [ "${1:-}" = setup ]; then
  rssh "$DN1" "mkdir -p $RSC/repo/docs/tools/screencast"
  rrsync -a "$HERE/" "$DN1:$RSC/repo/docs/tools/screencast/"
  rssh "$DN1" "bash $RSC/repo/docs/tools/screencast/setup-dn1.sh"; exit
fi
if [ "${1:-}" = spelling ]; then exec python3 "$HERE/lint-narration.py" --spelling "$HERE" "$REPO/docs/screencast"; fi
SERIES=${1:?usage: run.sh <ide|craw> <list|chapter|all|synth|captions|remix|dry|probe|lint|status|verify|plan|features> [NN] [--force]}; MODE=${2:?mode}; shift 2
BG=0; FLAGS=(); for a in "$@"; do [ "$a" = "--bg" ] && BG=1 || FLAGS+=("$a"); done
set -- "${FLAGS[@]+"${FLAGS[@]}"}"; REST=("$@"); ARG=${1:-all}; [ $# -gt 0 ] && shift || true
case "$MODE" in chapter) MODE=record ;; all) ARG=all; MODE=record ;; esac
case "$MODE" in verify|plan|features) exec python3 "$HERE/cast.py" "$SERIES" "$MODE" "${REST[@]}" ;; esac

# ---- the remote run: always a background job on dn1 with a log, followed from here.
# A dropped connection never re-runs the command: only the following (a read of the log) reconnects.
ids_of() { case "$ARG" in all|"") echo all;; *) echo "$ARG";; esac; }
sync_out() {      # copy back only the chapters named on the command line (or everything for `all`), only files newer than the local ones
  local ids=$1 inc=() n out="$REPO/docs/screencast/out/$SERIES/"
  mkdir -p "$out"
  if [ "$ids" != all ]; then
    for n in ${ids//,/ }; do [[ $n =~ ^[0-9]+$ ]] && n=$(printf %02d $((10#$n))); inc+=(--include "$n-*"); done
    inc+=(--exclude '*')
  fi
  echo "run.sh: copying outputs (only newer files) to $out"
  rrsync -a --update --out-format='  %n' "${inc[@]+"${inc[@]}"}" "$DN1:$RSC/out/$SERIES/" "$out" | grep -v '/$' || true
}
follow() {        # print the log of the run as it grows; returns the exit status of the remote command (75: refused, 99: connection lost)
  local L=$1 off=0 tmp bad=0 rc
  tmp=$(mktemp)
  while :; do
    if rssh "$DN1" "tail -c +$((off + 1)) $L" >>"$tmp" 2>/dev/null; then bad=0; else bad=$((bad + 1)); fi
    tail -c +$((off + 1)) "$tmp"; off=$(wc -c <"$tmp")
    if grep -q '^run.sh: finished, exit status' "$tmp"; then rc=$(sed -n 's/^run.sh: finished, exit status \([0-9]*\).*/\1/p' "$tmp" | tail -1); rm -f "$tmp"; return "${rc:-1}"; fi
    if [ "$bad" -ge 12 ]; then rm -f "$tmp"; echo "run.sh: lost the connection; the run goes on at $DN1. See it with: run.sh $SERIES log" >&2; return 99; fi
    sleep 3
  done
}
if [ "$MODE" = log ]; then
  L="\$HOME/$RSC/log/latest-$SERIES.log"
  rssh "$DN1" "tail -n 80 $L; test -e $L" || { echo "run.sh: no run of $SERIES in $RSC yet"; exit 1; }
  if rssh "$DN1" "grep -q '^run.sh: finished' $L"; then
    first=$(rssh "$DN1" "head -1 $L"); echo "run.sh: finished ($first)"
    case "$first" in *" record "*|*" remix "*|*" captions "*|*" combine "*) a=${first##*record }; sync_out "$(echo "${a%% *}")" ;; esac
  else echo "run.sh: still running (see again with: run.sh $SERIES log)"; fi
  exit 0
fi

rssh "$DN1" "mkdir -p $RSC/repo/docs/tools/screencast"
rrsync -a --delete --exclude __pycache__ "$HERE/" "$DN1:$RSC/repo/docs/tools/screencast/"
# Craw sources that slides may show (`file:`): samples, tour lessons, examples, templates (text files only)
CRAW_SRC=${CRAW_SRC:-/mnt/c/Code/Craw}
if [ -d "$CRAW_SRC" ]; then
  rssh "$DN1" "mkdir -p $RSC/craw-src"
  rrsync -a -m --include='*/' --include='*.craw' --include='*.crawform' --include='*.rs' --include='*.toml' --exclude='*' --exclude target/ --exclude '.craw/' \
    "$CRAW_SRC/samples" "$CRAW_SRC/tutorial-project" "$CRAW_SRC/examples" "$CRAW_SRC/templates" "$CRAW_SRC/benchmarks" "$DN1:$RSC/craw-src/" 2>/dev/null || true
fi
case "$MODE" in record|dry|probe) NICE=5;; *) NICE=10;; esac
# one recording at a time per series in one SC_HOME (outputs and work folders are shared); dry and probe have private folders and may run beside it
LOCK=""; [ "$MODE" = record ] && LOCK='flock -n -E 75 $HOME/'"$RSC/run-$SERIES.lock"
TAG="$SERIES-$MODE-$(date +%m%d-%H%M%S)-$$"
rssh "$DN1" 'bash -s' <<EOF
set -e
mkdir -p \$HOME/$RSC/log
L=\$HOME/$RSC/log/$TAG.log; R=\$HOME/$RSC/log/$TAG.sh
cat > \$R <<'RUNNER'
#!/bin/bash
echo "run.sh: $SERIES $MODE $ARG $*"
$LOCK env OMP_NUM_THREADS=4 OPENBLAS_NUM_THREADS=4 MKL_NUM_THREADS=4 SC_HOME=\$HOME/$RSC ionice -c3 nice -n $NICE \$HOME/screencast-venv/bin/python \$HOME/$RSC/repo/docs/tools/screencast/cast.py $SERIES $MODE $ARG $*
rc=\$?
[ \$rc = 75 ] && echo "run.sh: another recording of $SERIES is running in SC_HOME $RSC; wait for it (run.sh $SERIES log) or use another SC_HOME"
echo "run.sh: finished, exit status \$rc"
RUNNER
: > \$L; ln -sfn \$L \$HOME/$RSC/log/latest-$SERIES.log
setsid nohup bash \$R >> \$L 2>&1 < /dev/null &
EOF
L="\$HOME/$RSC/log/$TAG.log"
if [ "$BG" = 1 ]; then
  echo "run.sh: started in the background on $DN1 (log: $RSC/log/$TAG.log). Follow it with: run.sh $SERIES log"; exit 0
fi
[ "$MODE" = record ] && echo "run.sh: a recording takes minutes; if your tool cuts commands off after about 3 minutes, use --bg and 'run.sh $SERIES log' (the run itself is not stopped by a cut-off)" >&2
RC=0; follow "$L" || RC=$?
case "$MODE" in record|remix|captions|combine) [ "$RC" != 99 ] && sync_out "$(ids_of)" ;; esac
exit $RC
