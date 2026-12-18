#!/bin/bash
# Throwaway ssh server for the remote-development chapters (ide 59 to 62): 127.0.0.1:22227, user `dev`, HOME /tmp/ffremote.
#
# INSTALL into an SC_HOME on dn1 (once per SC_HOME; the keys are generated there, never kept in the repo):
#     bash ~/<SC_HOME>/repo/docs/tools/screencast/ide/batch7/ssh-kit/sshd.sh install ~/<SC_HOME>
# (any `run.sh` call puts the tool folder at ~/<SC_HOME>/repo/...; or copy this ssh-kit folder to dn1 and run its sshd.sh install).
# It makes <SC_HOME>/ssh/ with: sshd.sh (this file), bin/ssh and bin/podman (wrappers that setup-remote.sh copies to
# /tmp/ffcast/bin), rbin/ (first on dev's PATH), id_ed25519 (the client key, copied into the IDE's private HOME), the host key,
# authorized_keys, and /tmp/ffremote (dev's HOME: .bash_profile puts <SC_HOME>/ssh/rbin first on PATH, .cargo and .rustup link to
# yours). The chapters call `$SC_HOME/ssh/sshd.sh start` (and 61 `stop`/`start`) from a `shell:` step.
#
# How it works without root and without a `dev` account: sshd runs in its own user, mount, UTS and network namespace (nested inside
# the recording's namespace when started from a chapter). There a private /etc/passwd and /etc/group say that uid 1000 is `dev`
# with HOME /tmp/ffremote, the host name is dev-box, and sshd runs as that uid 1000 (mapped to your own account), so it is a
# non-root sshd that lets only `dev` in, by key. The private network means the Ports page lists only what dev-box itself listens
# on (not every port of the server): socat on 127.0.0.1:22227 passes each connection through a unix socket to a socat inside the
# namespace, which starts `sshd -i` for it. Nothing outside the namespace changes; the files it writes belong to your account.
#   sshd.sh install <SC_HOME> | start | stop | status
set -euo pipefail
PORT=22227
K=$(cd "$(dirname "$0")" && pwd)
R=$K/run

tree() { local c; for c in $(pgrep -P "$1" || true); do tree "$c"; done; echo "$1"; }

stop() {
  local f pid
  # both relays and every session under them (killing the sessions drops the IDE's connection, which 61 shows)
  for f in outer inner; do
    pid=$(cat "$R/$f.pid" 2>/dev/null || true)
    if [ -n "$pid" ] && kill -0 "$pid" 2>/dev/null; then kill $(tree "$pid") 2>/dev/null || true; fi
    for _ in $(seq 30); do { [ -n "$pid" ] && kill -0 "$pid" 2>/dev/null; } || break; sleep 0.1; done
    : > "$R/$f.pid"
  done
}

listening() { [ -S "$R/sshd.sock" ] && (exec 3<>/dev/tcp/127.0.0.1/$PORT) 2>/dev/null; }

case "${1:-}" in
install)
  SC=$(cd "${2:?usage: sshd.sh install <SC_HOME>}" && pwd)
  D=$SC/ssh; SRC=$K
  mkdir -p "$D/bin" "$D/rbin" "$D/run"
  [ "$SRC" = "$D" ] || { cp "$SRC/sshd.sh" "$D/"; cp "$SRC/bin/ssh" "$SRC/bin/podman" "$D/bin/"; }
  chmod +x "$D/sshd.sh" "$D/bin/"*
  # rbin: the account's rustup toolchain ahead of the system's cargo, through dev's own (neutral) path
  for t in cargo rustc rustdoc rustfmt rustup cargo-clippy cargo-fmt clippy-driver rust-analyzer rust-gdb; do
    [ -e "$HOME/.cargo/bin/$t" ] && ln -sfn "/tmp/ffremote/.cargo/bin/$t" "$D/rbin/$t"
  done
  [ -f "$D/id_ed25519" ] || ssh-keygen -q -t ed25519 -N '' -C dev-key -f "$D/id_ed25519"
  [ -f "$D/run/host_ed25519" ] || ssh-keygen -q -t ed25519 -N '' -C dev-box -f "$D/run/host_ed25519"
  cp "$D/id_ed25519.pub" "$D/run/authorized_keys"
  printf '%s\n' 'root:x:0:0:root:/root:/bin/bash' 'dev:x:1000:1000:dev:/tmp/ffremote:/bin/bash' \
    'nobody:x:65534:65534:nobody:/nonexistent:/usr/sbin/nologin' 'sshd:x:65534:65534::/run/sshd:/usr/sbin/nologin' > "$D/run/passwd"
  printf '%s\n' 'root:x:0:' 'dev:x:1000:' 'nogroup:x:65534:' > "$D/run/group"
  cat > "$D/run/sshd_config" <<EOS
Port $PORT
ListenAddress 127.0.0.1
HostKey $D/run/host_ed25519
AuthorizedKeysFile $D/run/authorized_keys
AllowUsers dev
PubkeyAuthentication yes
PasswordAuthentication no
KbdInteractiveAuthentication no
UsePAM no
StrictModes no
PrintMotd no
PrintLastLog no
AllowTcpForwarding yes
X11Forwarding no
Subsystem sftp internal-sftp
LogLevel INFO
EOS
  # dev's HOME (kept between installs: an earlier one may hold the project and its build cache)
  mkdir -p /tmp/ffremote
  [ -e /tmp/ffremote/.cargo ] || ln -s "$HOME/.cargo" /tmp/ffremote/.cargo
  [ -e /tmp/ffremote/.rustup ] || ln -s "$HOME/.rustup" /tmp/ffremote/.rustup
  [ -f /tmp/ffremote/.bashrc ] || printf '%s\n' "PS1='\\w \\\$ '" > /tmp/ffremote/.bashrc
  printf 'export PATH=%s:$PATH\n[ -f ~/.bashrc ] && . ~/.bashrc\n' "$D/rbin" > /tmp/ffremote/.bash_profile
  echo "installed the kit in $D (client key $D/id_ed25519, port $PORT); /tmp/ffremote/.bash_profile puts $D/rbin first"
  ;;
start)
  stop
  [ -f "$R/sshd_config" ] || { echo "sshd.sh: not installed (run: sshd.sh install <SC_HOME>)" >&2; exit 1; }
  : > "$R/sshd.log"
  # already the root of a user namespace (a recording): a mount and UTS namespace is enough; otherwise make a user namespace too
  if [ "$(id -u)" = 0 ]; then U=(unshare --mount --uts --net); else U=(unshare --user --map-root-user --mount --uts --net); fi
  setsid "${U[@]}" bash "$K/sshd.sh" _inner </dev/null >>"$R/sshd.log" 2>&1 &
  echo $! > "$R/inner.pid"
  setsid socat TCP-LISTEN:$PORT,bind=127.0.0.1,reuseaddr,fork UNIX-CONNECT:"$R/sshd.sock" </dev/null >>"$R/sshd.log" 2>&1 &
  echo $! > "$R/outer.pid"
  for _ in $(seq 100); do listening && exit 0; sleep 0.1; done
  echo "sshd.sh: sshd did not start:" >&2; tail -5 "$R/sshd.log" >&2; exit 1
  ;;
_inner)
  hostname dev-box
  ip link set lo up
  mount --bind "$R/passwd" /etc/passwd
  mount --bind "$R/group" /etc/group
  exec unshare --user --map-user=1000 --map-group=1000 \
    socat UNIX-LISTEN:"$R/sshd.sock",fork,unlink-early EXEC:"/usr/sbin/sshd -i -e -f $R/sshd_config"
  ;;
stop) stop ;;
status) if listening; then echo "sshd on 127.0.0.1:$PORT, relays $(cat "$R/outer.pid" "$R/inner.pid" | tr '\n' ' ')"; else echo "not running"; exit 1; fi ;;
*) echo "usage: sshd.sh install <SC_HOME> | start | stop | status" >&2; exit 2 ;;
esac
