#!/bin/bash
# Prepares a throwaway unprivileged sshd (own host key, key pair, known_hosts; nothing in ~/.ssh) and runs the
# real-ssh tests of the IDE against it: scripts/ssh-test.sh [extra cargo test args]
# Run it where cargo works (the build server).  The folder is removed afterwards.
set -euo pipefail
D=$(mktemp -d /tmp/rs-sshd-XXXXXX)
trap 'rm -rf "$D"' EXIT
ssh-keygen -q -t ed25519 -N '' -f "$D/id_test"
ssh-keygen -q -t ed25519 -N '' -f "$D/host_key"
cp "$D/id_test.pub" "$D/authorized_keys"
chmod 600 "$D/authorized_keys" "$D/id_test" "$D/host_key"
PORT=$(python3 -c 'import socket; s=socket.socket(); s.bind(("127.0.0.1",0)); print(s.getsockname()[1])')
echo "$PORT" > "$D/port"
cat > "$D/sshd_config" <<CONF
Port $PORT
ListenAddress 127.0.0.1
HostKey $D/host_key
AuthorizedKeysFile $D/authorized_keys
PidFile $D/sshd.pid
PasswordAuthentication no
KbdInteractiveAuthentication no
UsePAM no
StrictModes no
LogLevel ERROR
CONF
# The tests live in forge-kit (`remote::ssh_it`); there is no `ide/` crate any more.
cd "$(dirname "$0")/.."
RS_SSH_TEST_DIR=$D cargo test -p forge-kit --lib remote::ssh_it -- --nocapture "$@"
