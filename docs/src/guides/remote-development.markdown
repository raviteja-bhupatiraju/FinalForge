# Remote and container development

The Final Forge windows stay on your computer. The project's **files,
language servers, builds, programs, terminal and debugger** can live
somewhere else: on a machine you reach over **SSH**, in a **WSL
distribution**, or in a **dev container** (Docker or Podman). Nothing is
installed on the other side except what the project needs anyway (cargo,
rust-analyzer, zls, nimlangserver, gdb...): Final Forge starts those
programs through `ssh host ...`, `wsl -d distro -- ...` or `docker exec -i
...` and talks to them over their standard input and output.

Open **Tools > Remote > Show Remote Hosts** (or **View > Tool Windows > Remote**). The tool bar there (hover a
button for its tip) connects, disconnects, adds and edits hosts, imports
`~/.ssh/config`, reopens in a container, opens a terminal on the remote,
lists the remote's toolchains and checks your SSH keys. The same commands
are in **Tools > Remote** and the command palette. The status bar shows the
connection: `SSH: dev ●` when it is up, `reconnecting (2)` while it tries
again.

## What you need

| To use | Install on this computer | Install on the other side |
| --- | --- | --- |
| SSH | the OpenSSH client (`ssh`; on Windows: Settings > Apps > Optional features > OpenSSH Client) and `tar` (included in Windows 10 and later) | `sshd`, `bash`, `find`, `tar`, plus the project's tools |
| WSL | Windows with WSL (`wsl --install`) | the project's tools |
| Dev containers | Docker (Desktop) or Podman | nothing: the image has them |

If one is missing, the dialog that appears says how to get it.

## SSH hosts

1. **Import** (the arrow button) saves every host named in
   `~/.ssh/config`; **Add Host** saves one typed as `user@host:port`;
   **Edit Host** sets the user, port, identity file, jump host (ProxyJump)
   and the default folder. A host imported from the config keeps only its
   alias, so `HostName`, `User`, `IdentityFile`, `ProxyJump` and the rest
   keep coming from the config file.
2. Select a host and **Connect**; type the folder to open (`~` is the home
   folder).
3. The first time, Final Forge shows the host's **key fingerprints** and
   asks whether to trust it. A changed key is never accepted silently; the
   message says to remove the old one with `ssh-keygen -R host` if you know
   the host was reinstalled.
4. The folder is copied into a **local mirror**
   (`~/.cache/final-forge/remote/...`, or `%LOCALAPPDATA%` on Windows) and
   opened as a project. Editing, the Projects tree, search and the file
   watcher all work on the mirror; every few seconds (and right after you
   save) the two sides are compared and what changed is copied across, in
   both directions. A file changed on both sides is left alone and reported
   in the status line. Build output (`target`, `.git`, `node_modules`,
   `zig-out`...) and files over 5 MB stay on the remote side. Deleting a
   file on one side deletes it on the other.

Connections never ask for a password: they are non-interactive. Use a key:
`ssh-keygen -t ed25519`, `ssh-copy-id host`, and `ssh-add` for a key with a
passphrase (**SSH Keys and Agent** shows what the agent holds and what to
type). When the link drops, Final Forge retries with growing delays (2, 4, 8,
16, then every 30 seconds) and restarts the language server when the link
is back.

### What runs where

* **Language servers**: rust-analyzer, nimlangserver, zls and `craw lsp` are
  started on the remote when they are installed there. Every path and URI
  in the conversation is translated between the mirror and the remote
  folder. Go-to-definition into the standard library or a crate in the
  registry fetches that file into a read-only cache first. If a server is
  missing, the status bar says so and **Remote Toolchains** says how to
  install it.
* **Build and run**: <kbd>F9</kbd> and Compile build on the remote
  (changed files are sent first), with the compiler's messages in Problems
  at their mirrored files, and run the program there (Output pane, or a
  terminal tab when the run configuration says so). The Test Explorer runs
  tests there.
* **Debugging**: gdb with its DAP interpreter (gdb 14 or later) runs on the
  remote; breakpoints and stack frames are mapped.
* **Terminal**: **Open a Terminal on the Remote**.

## Ports

**Tools > Remote > Show Forwarded Ports** (or **View > Tool Windows > Ports**) lists what the remote is listening
on (**Detect Ports**) and forwards a port to `localhost` with `ssh -L` (with
a dev container the `forwardPorts` are published when it starts, and WSL
shares `localhost`). On Linux and macOS the session's shared ssh connection
(its control master) takes the forward over, and **Stop Forwarding** cancels
it there (`ssh -O cancel`) while the connection stays; without a shared
connection (Windows) each forward is an `ssh` process of its own.
**Open in Browser** opens the forward.

## WSL as a workspace

A WSL distribution saved as a host (the import button lists them, on
Windows) opens a folder in it as a project at
`\\wsl.localhost\<distro>\...`. No copy is made: Windows and the
distribution share the files. The language server, builds and debugger run
inside the distribution. (Run > Select Target is the lighter option, for
projects that live on the Windows drive; see [Building in WSL](wsl.markdown).)

## Dev containers

A dev container runs commands the project's own file names, so **Reopen in
Container** is refused in Restricted Mode until you trust the folder (see
[Workspace trust](settings.markdown#workspace-trust-and-restricted-mode)).


**Tools > Remote > Reopen in Container** reads
`.devcontainer/devcontainer.json` (or `.devcontainer.json`), builds or
pulls the image, starts a container with the project folder mounted at
`/workspaces/<name>`, runs the lifecycle commands (`onCreateCommand`,
`postCreateCommand` the first time, `postStartCommand` every time) and
moves the language server, builds, terminal and debugger into it. The
output of each step appears in the Output pane. If the project has no
configuration, Final Forge offers to write one. **Rebuild and Reopen**
recreates the container; **Reopen Folder Locally** goes back. The
container is named after the folder, so the next Reopen finds it again.

When you exit Final Forge or choose **Reopen Folder Locally**, the
container is stopped, not removed, as VS Code does by default. Ending
Final Forge another way stops it too: logging off or shutting down, and
on Linux and macOS `kill` (SIGTERM) or a closed terminal (SIGHUP), run
the same exit as closing the window. The exit waits at most 5 seconds
for the container to stop; a slower stop finishes after Final Forge has
gone. A second SIGTERM ends Final Forge at once. What was
installed in it stays, and the next **Reopen in Container** starts it
again. To leave it running instead, set `"shutdownAction": "none"` in
`devcontainer.json`. You then stop it yourself: `docker ps` (or
`podman ps`) lists it as `final-forge-<folder>-<hash>`, and
`docker stop <name>` stops it.

Supported keys: `image`, `build` (`dockerfile`, `context`, `args`,
`target`), `workspaceFolder`, `workspaceMount`, `mounts`, `forwardPorts`,
`containerUser`, `remoteUser`, `containerEnv`, `remoteEnv`, `runArgs`,
`init`, `privileged`, `capAdd`, `securityOpt`, `shutdownAction`
(`stopContainer`, the default, or `none`), and the four lifecycle
commands; `${localWorkspaceFolder}`, `${containerWorkspaceFolder}`,
`${localEnv:NAME}` expand. Not supported, and said so when the file uses
them: Docker Compose (`dockerComposeFile`), Dev Container Features
(`features`: put the tools in the image) and `initializeCommand`.

## Not yet

* File watching on the remote is polling (every 3 seconds over SSH); there
  is no inotify-based push, and no live view of a remote file that changed
  while you have unsaved edits to it (the conflict is reported instead).
* Several remote workspaces at once: one is active at a time.
* Docker on a remote SSH host (containers on another machine).
