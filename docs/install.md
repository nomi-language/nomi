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
arm64, and the amd64 build for Windows, which arm64 Windows runs too. Homebrew, a download by hand and building
from source are under "Other ways to install" below.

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

It needs Neovim 0.11 or newer and a C compiler, to build the grammar. To
debug, it needs nvim-dap.

**Helix**

```console
$ nomi editor install helix
```

It needs a C compiler, to build the grammar.

<!-- end tabs -->

## 3. Run a program

```console
$ nomi new hello
$ cd hello
$ nomi run
hello
```

`nomi new` writes `main.nomi`, which prints `hello`, and a `nomi.toml`.
Edit `main.nomi` and run it again. From here, [First Steps](/learn/values/)
teaches the language, `nomi` with no arguments starts the REPL, and
`nomi build` writes an executable that needs nothing installed
where it runs.

## Update

```console
$ nomi upgrade
```

It replaces `nomi` with the latest release and rewrites the files of each
editor `nomi editor install` set up, so the two match; restart the editor
afterward. `nomi --version` names an editor whose files are from another
version.

A `nomi` from Homebrew or built from source is updated the way it was
installed, `brew upgrade nomi` or the commands below, and then `nomi editor
install <editor>` writes the editor's files from it.

## Other ways to install

### The install script's options

The macOS and Linux script downloads the release archive for your machine
and checks its SHA-256 against the release's checksums. When `~/.nomi/bin`
is not on your `PATH`, it adds a line that puts it there to your shell's
profile (zsh, bash or fish) and says which file it changed.
`NOMI_VERSION=v0.0.1` installs that release in place of the latest, and
`NOMI_INSTALL_DIR` names another directory. `NOMI_NO_MODIFY_PATH=1`
changes no profile and prints the line to add instead, as the script does
for a shell other than zsh, bash and fish. `NOMI_REPLACE=1` is replace
mode ("Moving from a source build" below). Windows' script, `install.ps1`
("Windows" below), takes the same variables, and with
`NOMI_NO_MODIFY_PATH=1` it leaves the user `PATH` as it is.

When your `PATH` finds another `nomi` before the one just installed, the
script names that file, says what it is and gives the command that removes
it. It changes nothing.

### Moving from a source build

One command installs the release and removes a `nomi` built from source:

```console
$ curl -fsSL https://nomi-lang.org/install.sh | NOMI_REPLACE=1 sh
```

On Windows:

```console
PS> $env:NOMI_REPLACE=1; irm https://nomi-lang.org/install.ps1 | iex
```

After the install, the script looks at every other `nomi` on your `PATH`:

- It removes one built from source, and names each file it removed.
- It leaves one from Homebrew, which `brew uninstall nomi` removes, and
  one that is another release or that it cannot identify. It names each.

Then the new `nomi` rewrites the files of each editor that has Nomi
support, a Zed dev extension included (`nomi editor install --installed
--force`). Restart the editor afterward. The clone stays where it is, and
you can delete it. Nomi's caches clear themselves.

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
into, which `nomi` looks for beside itself. Keep them in one directory. An
archive whose name ends in `_engines.tar.gz` holds engines alone, and `nomi`
downloads one when it needs it.

The binaries are not signed. On macOS, Gatekeeper quarantines a file
downloaded with a browser and refuses to run the unsigned `nomi` from it.
Clear it from the archive before you unpack it:
`xattr -d com.apple.quarantine nomi_v0.0.1_darwin_arm64.tar.gz`. The script and Homebrew
download with tools that set no quarantine.

On Windows the install script does this ("Windows" below). By hand,
download `nomi_<version>_windows_amd64.tar.gz`, check it with `Get-FileHash`
against its line in the checksums file, and unpack it with Windows' own `tar`
into a directory on your `PATH`.

A release `nomi` needs nothing else installed. On Linux it runs on any
distribution, since its executables are static, and so are those that `nomi
build` writes.

### From source

You need git and Rust 1.92 or newer:

```console
$ git clone https://github.com/nomi-language/nomi.git
$ cargo build --release --manifest-path nomi/rust/Cargo.toml -p nomi-cli -p nomi-vm -p nomi-compile
```

That writes `nomi-rs`, `nomi-engine` and `nomi-engine-compiler` to
`nomi/rust/target/release`. Put the three in one directory on your `PATH`,
the first as `nomi`:

```console
$ install -m 755 nomi/rust/target/release/nomi-rs ~/.local/bin/nomi
$ install -m 755 nomi/rust/target/release/nomi-engine nomi/rust/target/release/nomi-engine-compiler ~/.local/bin
$ nomi --version
nomi 0123456789ab (darwin/arm64)
```

`nomi --version` prints the commit, with `-dirty` appended when the checkout
had uncommitted changes. `git pull` and the same commands keep it current.

## Editors

`nomi` carries each editor's files and `nomi editor install <editor>`
writes them where the editor reads them, so they match the compiler's
version. On macOS the C compiler Helix and Neovim need is the Xcode
Command Line Tools (`xcode-select --install`). `nomi editor uninstall
<editor>` removes an editor's files. The tooling reference's "Setting up
an editor" says what each install writes.

A release `nomi` carries the VS Code extension and the Zed extension's
compiled code. A `nomi` built from source carries neither, since they are
built apart from it: from a clone, `make install-vscode` (Node 22+ and Rust)
and `make install-zed` (Rust through rustup with the `wasm32-wasip2` target)
build and install them.

## What `nomi` needs besides itself

To run, check, test and format a project, nothing, whichever way `nomi` was
installed. That includes the project's dependencies: `nomi` fetches the
packages `nomi.toml` names from their repositories' hosts itself (`nomi
add`, `nomi fetch`), and writes the project's `nomi.toml` dependencies and
`nomi.lock`. A package in a private repository, or on a host other than
GitHub, GitLab, Codeberg, Bitbucket and sourcehut, needs `git` on `PATH`
(the tooling reference's "Private packages").

The editor's language server never downloads packages. Run `nomi fetch` in
the project once, which downloads every package the project needs, so the
editor finds them and `--offline` commands need no network.

`nomi build` is where a release and a source build differ.

### What a release carries

`nomi build` writes your program into an engine. A release has the engines of
its own platform and the WebAssembly modules beside `nomi`, so a build for
this machine or for WebAssembly needs nothing else and no network. For another
platform (`--target`), `nomi build` downloads that platform's engines from
the release and checks them against the release's checksums.

A release is also one git tag of the compiler's repository (`v0.0.1`),
which versions the `lib/` packages in it too. A release `nomi` takes the
`lib/` packages at its own version, so `nomi add` of a library fails and
names the tag when the repository lacks its release's tag.

### What a source build needs

A `nomi` built from source downloads no engine, unless the checkout is at a
release's tag. For WebAssembly, build the
modules and put them beside `nomi`:

```console
$ rustup target add wasm32-wasip1
$ cargo build --release --manifest-path nomi/rust/Cargo.toml --target wasm32-wasip1 -p nomi-vm -p nomi-reactor -p nomi-page
$ install -m 644 nomi/rust/target/wasm32-wasip1/release/{nomi-engine,nomi_engine_reactor,nomi-engine-web}.wasm ~/.local/bin
```

For another platform it needs that platform's engines. Build them there, in a
checkout:

```console
$ cargo build --release --manifest-path nomi/rust/Cargo.toml -p nomi-vm -p nomi-compile
```

Put `nomi/rust/target/release/nomi-engine` at `<dir>/linux_amd64/nomi-engine`,
for `linux/amd64`, and set `NOMI_ENGINE_DIR` to `<dir>`. The tooling
reference's "The engine a program is written into" lists where else it is
looked for.

## Windows

A release has an amd64 build for Windows. Neither it nor a program built for
Windows has been tried there yet.

The PowerShell script of step 1 above runs in Windows PowerShell 5.1 and
PowerShell 7 with no change to the execution policy. It needs Windows 10 version 1803 or later, for the
`tar.exe` that unpacks the release. It checks the archive against its SHA-256
and puts `nomi.exe` and its engines in `%USERPROFILE%\.nomi\bin`. When that
directory is not on `PATH`, it adds it to your user `PATH` and to the
window's, so `nomi` works in the same window. On arm64 Windows it installs the
amd64 build, which Windows runs under emulation. Run again, it replaces
`nomi.exe`, even one that is running. Homebrew is for macOS and Linux.

Set Git's `core.autocrlf` to `false` before cloning to build from source,
since `nomi` carries the standard library's sources as they are checked out.

Where Windows differs:

- `nomi build` with no `-o` writes `<entry>.exe`.
- Paths in a Nomi program use `/`, and std::fs also takes `\`; a drive is
  `C:/Users`.
- Through a std::fs `Dir` on the disk, a `..` after a symlink is taken off
  the path's text before the link is followed. With `up` a link,
  `sub/up/../a.txt` is `sub/a.txt`, which is `NotFound` when missing. On
  macOS, Linux and in memory the link is followed first, and the path is
  `InvalidPath` when its `..` then leads outside. Neither answer leaves the
  directory.
- The debugger's integrated terminal needs Windows 10 version 1803 or later
  (it connects over a Unix socket).
