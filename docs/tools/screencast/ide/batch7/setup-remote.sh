#!/bin/bash
# Private HOME of the IDE for the remote chapters: an ssh config with a neutral host alias, the throwaway key, and the ssh wrapper
# (OpenSSH reads ~/.ssh from the passwd entry, so the wrapper points it at this HOME).  usage: setup-remote.sh <chapter id> [nokill]
set -e
H=/tmp/ffcast/home-ide-$1
mkdir -p "$H/.ssh" /tmp/ffcast/bin
chmod 700 "$H/.ssh"
cp "$SC_HOME/ssh/id_ed25519" "$H/.ssh/id_dev"
chmod 600 "$H/.ssh/id_dev"
cp "$SC_HOME/ssh/bin/ssh" /tmp/ffcast/bin/ssh
cat > "$H/.ssh/config" <<EOS
# Machines I work on
Host dev-box
    HostName 127.0.0.1
    Port 22227
    User dev
    IdentityFile $H/.ssh/id_dev
    IdentitiesOnly yes

Host build-server
    HostName 127.0.0.1
    Port 22227
    User dev
    IdentityFile $H/.ssh/id_dev
    IdentitiesOnly yes
EOS
printf '[user]\n\tname = Dana Reyes\n\temail = dana@example.com\n[init]\n\tdefaultBranch = main\n' > "$H/.gitconfig"
# the capture runs the IDE as a mapped root in a user namespace: tar would try to give the mirrored files the remote owner and fail
cat > /tmp/ffcast/bin/tar <<'EOS'
#!/bin/bash
exec /usr/bin/tar --no-same-owner "$@"
EOS
chmod +x /tmp/ffcast/bin/tar
cp "$SC_HOME/ssh/bin/podman" /tmp/ffcast/bin/podman
# ssh keeps a shared connection alive for ten minutes after the IDE is gone: end any left from an earlier recording, so that the host key
# question and the first copy are shown again
[ "$2" = nokill ] || pkill -f 'final-forge/ssh/cm-[^ ]* \[mux\]' || true
