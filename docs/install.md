# Installing Nomi

`nomi` is the compiler, the test runner, the formatter, the language server
(`nomi lsp`) and the debugger (`nomi dap`) in one command. Nomi is
pre-release, and every `0.0.x` release may break the one before, so update
often.

## 1. Install

<!-- tabs: os -->

**macOS**

```console
$ curl -fsSL https://nomi-lang.org/install.sh | sh
```

It puts `nomi` in `~/.nomi/bin` and adds that directory to your `PATH`, so
a new terminal has it.

**Linux**

```console
$ curl -fsSL https://nomi-lang.org/install.sh | sh
```

It puts `nomi` in `~/.nomi/bin` and adds that directory to your `PATH`, so
a new terminal has it.

**Windows**

```console
PS> irm https://nomi-lang.org/install.ps1 | iex
```

Run it in PowerShell. It puts `nomi.exe` in `%USERPROFILE%\.nomi\bin` and
adds that directory to your user `PATH`, so this window and new ones have
it.

<!-- end tabs -->

Each script installs the latest release: for macOS and Linux on amd64 or
arm64, and the amd64 build for Windows, which arm64 Windows runs too. You
can also use [Homebrew](/tooling/install/#homebrew), [download an
archive](/tooling/install/#by-hand) or [build from
source](/tooling/install/#from-source).

## 2. Set up your editor

<!-- tabs: editor -->

**Zed**

```console
$ nomi editor install zed
```

Restart Zed afterward.

**VS Code**

```console
$ nomi editor install vscode
```

It needs the `code` command on your `PATH`.

**Neovim**

```console
$ nomi editor install nvim
```

It needs Neovim 0.11 or newer and a C compiler, to build the grammar (on
macOS, `xcode-select --install`). To debug, it needs nvim-dap.

**Helix**

```console
$ nomi editor install helix
```

It needs a C compiler, to build the grammar (on macOS, `xcode-select
--install`).

<!-- end tabs -->

[Setting up an
editor](/tooling/editors-and-debugger/#setting-up-an-editor-nomi-editor)
says what each command writes and how to remove it.

## 3. Run a program

```console
$ nomi new hello
$ cd hello
$ nomi run
hello
```

`nomi new` writes `main.nomi`, which prints `hello`, and a `nomi.toml`.
Edit `main.nomi` and run it again. From here, the [Language
Tour](/introduction/) teaches the language. If you have never programmed,
[the book](/book/) teaches programming from the beginning.

## Update

```console
$ nomi upgrade
```

It replaces `nomi` with the latest release and rewrites the files of each
editor `nomi editor install` set up. Restart the editor afterward.

A `nomi` from Homebrew or built from source is updated the way it was
installed: `brew upgrade nomi`, or `git pull && make build-cli` in the
clone. After either, `nomi upgrade` rewrites the editors' files.

## Other ways to install

### The install script's options

Each script downloads the release archive for your machine and checks its
SHA-256 against the release's checksums. When the install directory is not
on your `PATH`, the macOS and Linux script adds a line to your shell's
profile (zsh, bash or fish) and says which file it changed. For another
shell it prints the line to add.

Both scripts read these environment variables:

| Variable | What it does |
|---|---|
| `NOMI_VERSION=v0.0.1` | Installs that release in place of the latest. |
| `NOMI_INSTALL_DIR` | The directory to install in, in place of `~/.nomi/bin`. |
| `NOMI_NO_MODIFY_PATH=1` | Leaves the profile, or on Windows the user `PATH`, as it is, and prints what to add. |
| `NOMI_REPLACE=1` | Removes a `nomi` built from source ([below](/tooling/install/#moving-from-a-source-build)). |

When your `PATH` finds another `nomi` before the one just installed, the
script names that file and says how to remove it. It leaves the file alone.

### Moving from a source build

One command installs the release and removes a `nomi` built from source:

```console
$ curl -fsSL https://nomi-lang.org/install.sh | NOMI_REPLACE=1 sh
```

On Windows:

```console
PS> $env:NOMI_REPLACE=1; irm https://nomi-lang.org/install.ps1 | iex
```

After the install, the script removes every other `nomi` on your `PATH`
that was built from source, and names it. It names and leaves one from
Homebrew, another release, and one it cannot identify. Then the new `nomi`
rewrites the files of each editor that has Nomi support, a Zed dev
extension included. Restart the editor afterward. You can delete the clone.

### Homebrew

On macOS or Linux:

```console
$ brew install nomi-language/nomi/nomi
```

`brew upgrade nomi` updates it.

### By hand

Download the archive for your platform from the
[release page](https://github.com/nomi-language/nomi/releases),
`nomi_<version>_<os>_<arch>.tar.gz`, and `nomi_<version>_checksums.txt`
beside it. Check the archive against its line in the checksums file, and
unpack it into a directory on your `PATH`:

```console
$ shasum -a 256 nomi_v0.0.1_darwin_arm64.tar.gz
$ tar -xzf nomi_v0.0.1_darwin_arm64.tar.gz -C ~/.local/bin
$ nomi --version
nomi v0.0.1 (0123456789ab, darwin/arm64)
```

The archive holds `nomi` and the engines that `nomi build` writes a program
into, which `nomi` looks for beside itself. Keep them in one directory.

The binaries are not signed. On macOS, Gatekeeper quarantines a file
downloaded with a browser and refuses to run the unsigned `nomi` from it.
Clear it from the archive before you unpack it:
`xattr -d com.apple.quarantine nomi_v0.0.1_darwin_arm64.tar.gz`. The
script and Homebrew set no quarantine.

On Windows, download `nomi_<version>_windows_amd64.tar.gz`, check it with
`Get-FileHash` against its line in the checksums file, and unpack it with
Windows' own `tar` into a directory on your `PATH`.

On Linux a release runs on any distribution, since its executables are
static, and so are those that `nomi build` writes.

### From source

You need git, make and Rust 1.92 or newer:

```console
$ git clone https://github.com/nomi-language/nomi.git
$ cd nomi
$ make build-cli
$ nomi --version
nomi 0123456789ab (darwin/arm64)
```

That builds `nomi` and its engines and installs them in `~/.cargo/bin`,
or in the directory `BIN_DIR` names (`make build-cli BIN_DIR=~/bin`).
`nomi --version` prints the commit, with `-dirty` after it when the
checkout had uncommitted changes.

On Windows, without `make`, set Git's `core.autocrlf` to `false` before
cloning, since `nomi` carries the standard library's sources as they are
checked out. Then build with Cargo, and copy `nomi-rs.exe`, as `nomi.exe`,
and the two engines from `target\release` into a directory on your `PATH`:

```console
PS> cargo build --release -p nomi-cli -p nomi-vm -p nomi-compile
```

#### What a source build needs

A `nomi` built from source downloads no engine, unless the checkout is at a
release's tag, and carries no VS Code or Zed extension.

- **The VS Code extension:** `make install-vscode`, with Node 22 or newer.
- **The Zed extension:** `make install-zed`, after `rustup target add
  wasm32-wasip2`.
- **WebAssembly builds** (`nomi build --web` and `--target wasip1/wasm`):
  `rustup target add wasm32-wasip1`, and then `make build-cli` installs
  those engines too.
- **Another platform** (`--target linux/amd64`): on that platform, `cargo
  build --release -p nomi-vm -p nomi-compile`. Put its
  `target/release/nomi-engine` at `<dir>/linux_amd64/nomi-engine` and set
  `NOMI_ENGINE_DIR` to `<dir>`. [The engine a program is written
  into](/tooling/building/#the-engine-a-program-is-written-into) lists the
  other places.

## What `nomi` needs besides itself

To run, check, test and format a project, nothing. `nomi` fetches the
packages `nomi.toml` names from their hosts itself. Only a private
repository, or one on a host other than GitHub, GitLab, Codeberg,
Bitbucket and sourcehut, needs `git` on `PATH` ([Private
packages](/tooling/packages-and-dependencies/#private-packages)).

The editor's language server never downloads packages. After cloning a
project, run `nomi fetch` in it once.

`nomi build` writes your program into an engine. A release has the engines
of its own platform and for WebAssembly beside `nomi`. For another platform
(`--target`), it downloads that platform's engines from the release and
checks them against the release's checksums.

## Windows

The PowerShell script of step 1 above runs in Windows PowerShell 5.1 and
PowerShell 7 with no change to the execution policy. It needs Windows 10
version 1803 or later, for the `tar.exe` that unpacks the release. The
script and `nomi upgrade` both replace a `nomi.exe` that is running, such as
the one your editor started. The old file stays as `nomi.exe.old` until the
next upgrade.

Where Windows differs:

- `nomi editor install helix` has Helix build every grammar that it knows, not
  Nomi's alone.
- A lock that `fs.lock` takes also stops other programs' reads and writes,
  and part of one cannot be released.
- Stopping a program that yours started stops that program alone, and not
  those that it started.
- `std::net` looks up a host's addresses and a service's port, and no other DNS
  record.

[Feature status](feature-status.md) has the rest, by the part of std it is in.
