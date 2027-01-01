# Releasing Nomi

This is the maintainer's checklist for cutting a release, with `v0.0.1` as
the version. Users install a release as `docs/install.md` says. Each step says
whether a script does it or it is done by hand.

## What a release is

A release is one git tag of this repository, `vX.Y.Z`, and a GitHub release
of that tag holding the archives `scripts/release.sh` builds:

| Archive | Holds |
|---|---|
| `nomi_<version>_<os>_<arch>.tar.gz` | `nomi`, its two engines `nomi-engine` and `nomi-engine-compiler`, and the three WebAssembly modules |
| `nomi_<version>_<os>_<arch>_engines.tar.gz` | the two engines, for `nomi build --target` on another platform |
| `nomi_<version>_wasip1_wasm_engines.tar.gz` | the three modules: `nomi-engine.wasm`, `nomi_engine_reactor.wasm` and `nomi-engine-web.wasm` |
| `nomi_<version>_checksums.txt` | the SHA-256 of every archive |

The five platforms are darwin/arm64, darwin/amd64, linux/amd64, linux/arm64
and windows/amd64, so a release has 11 archives. The executables of Windows end
in `.exe`, and its archives are `.tar.gz` as the others are. `nomi build`, `nomi
upgrade` and the install scripts check a download against the checksums file,
and the Homebrew formula is rendered from it.

The binaries are not signed and not notarized.

The version given to `scripts/release.sh` must be the release's tag, and
with no version it takes the tag at HEAD. `nomi` is built as that version
(`NOMI_BUILD_RELEASE`), which makes it the release: `nomi --version` prints
it, `nomi build` downloads an engine that is not beside it from the release of
that tag, and the first-party libraries are taken at it. The script refuses a
version that is not a release version (`vX.Y.Z` or a prerelease of it), as
`scripts/release-tags.sh` does.

The script's comment says what each step makes and what a machine needs for
it. To try the build without publishing, name a prerelease such as
`v0.0.0-dryrun`. With no step it builds the archives of this machine, and
`NOMI_RELEASE_DIST=<dir>` writes them to another directory than `dist/`:

```console
$ export NOMI_RELEASE_DIST="$(mktemp -d)"
$ scripts/release.sh v0.0.0-dryrun
$ cargo test --manifest-path rust/Cargo.toml -p nomi-repo --test release
```

The test installs that release from a server on this machine and runs it.

The release workflow's manual run (`workflow_dispatch`) builds every platform
the same way and keeps the archives as a workflow artifact.

## Versions

Versions follow semantic versioning, with one rule for `0.0.x`: every
`0.0.x` release may break the one before, as every `0.x` minor release and
every major release may. The tooling reference's "Packages and dependencies"
says how `nomi` reads versions. The one tag also versions every first-party
package under `lib/`: a release `nomi` takes them at its own version, so
`lib/` packages are never tagged apart.

## Cutting a release

1. **The release commit, on `next`, by hand.** Set `tour/release.txt` to the
   version. The site's header shows it, linked to the release's page, and
   `scripts/release-tags.sh --create` makes no tag for another version.

   Gather the release's notes in `next-notes.txt` as for any batch.
2. **The whole-tree check and the publish.** `make check-full` on `next`,
   then `RELEASE=v0.0.1 make publish-main`. Before it pushes anything it
   refuses a `tour/release.txt` that holds another version, a tag that
   exists, and what `scripts/release-tags.sh v0.0.1` refuses. It then
   pushes `next`'s tree to `main` as one commit, tags that commit,
   pushes the tag and moves the `release` branch to the commit.
   `publish-main` refuses to run without `RELEASE`; `RELEASE=none`
   publishes to `main` without a tag and leaves `release` where it is.

   The site at nomi-lang.org is built from `release`, not from `main`, so
   its pages describe what the newest release installs. A change to the
   docs alone reaches the site with the next release. Cloudflare builds
   no other branch: its previews are off.
3. **The tag, when step 2 could not make it.** In a clean checkout of the
   new `main` commit:

   ```console
   $ scripts/release-tags.sh v0.0.1
   $ scripts/release-tags.sh --create v0.0.1
   $ git push origin v0.0.1
   ```

   The first command checks that every `lib/` package names itself and names
   its neighbors by `dir` alone; the second makes the annotated tag at
   HEAD; the push is by hand. The pre-push hook lets a tag through.
4. **The archives and checksums.** Pushing the tag runs
   `.github/workflows/release.yml`. One job runs `scripts/release.sh v0.0.1
   parts`, which builds the modules and the two editor extensions. A job for
   each platform, on a runner of that platform, runs the script with the
   platform's triple. The last job runs it with `checksums`, which refuses to
   go on when an archive is missing, and attaches the archives and the
   checksums file to a GitHub release of the tag with generated notes. Watch
   the run: `gh run watch`.

   When Actions cannot run it, build by hand from a clean checkout at the tag.
   Run the `parts` step once, and each triple on a machine of its platform with
   that `dist/parts` copied to it. A Mac with Xcode's command line tools builds
   both macOS triples. Gather every archive in one `dist/`:

   ```console
   $ scripts/release.sh v0.0.1 parts aarch64-apple-darwin x86_64-apple-darwin
   $ scripts/release.sh v0.0.1 x86_64-unknown-linux-musl     # on Linux, amd64
   $ scripts/release.sh v0.0.1 aarch64-unknown-linux-musl    # on Linux, arm64
   $ scripts/release.sh v0.0.1 x86_64-pc-windows-msvc        # on Windows, in Git Bash
   $ scripts/release.sh v0.0.1 checksums
   $ gh release create v0.0.1 --generate-notes dist/*.tar.gz dist/nomi_v0.0.1_checksums.txt
   ```

   The script refuses a `nomi` built for the machine it runs on that does not
   name the version, the commit and the platform.
5. **Check the release.** Install it the way a user does, into a scratch
   directory, from a checkout's script (the site may still serve the one
   before):

   ```console
   $ NOMI_NO_MODIFY_PATH=1 NOMI_INSTALL_DIR="$(mktemp -d)" sh scripts/install.sh
   ```

   It must name `v0.0.1` and run `nomi --version`, and leave `nomi`, its two
   engines and the three modules in the directory. `NOMI_NO_MODIFY_PATH=1`
   keeps the scratch directory out of your shell profile. On Windows, from a
   checkout in PowerShell, the same leaves your user `PATH` as it is:

   ```console
   PS> $env:NOMI_NO_MODIFY_PATH=1; $env:NOMI_INSTALL_DIR="$env:TEMP\nomi-check"
   PS> Get-Content -Raw scripts\install.ps1 | iex
   ```
6. **The Homebrew formula.** The tap is the repository
   `nomi-language/homebrew-nomi`, which `brew install
   nomi-language/nomi/nomi` reads. The release workflow's last step pushes
   the formula `scripts/release.sh` rendered from the release's checksums
   to it as `Formula/nomi.rb`, in a commit named `nomi v0.0.1`. A
   prerelease's is not pushed. Check that
   the tap's newest commit names the release, then:

   ```console
   $ brew update && brew upgrade nomi && brew test nomi
   ```

   The step pushes with a deploy key: an SSH key whose public half is a
   deploy key of the tap with write access, and whose private half is the
   Actions secret `HOMEBREW_TAP_DEPLOY_KEY` of this repository. Without
   the secret the step fails the run, after the archives are attached.
   Then, and when Actions cannot run, render and push the formula by hand
   from a clone of the tap beside this checkout:

   ```console
   $ gh release download v0.0.1 --pattern nomi_v0.0.1_checksums.txt
   $ scripts/homebrew-formula.sh v0.0.1 nomi_v0.0.1_checksums.txt > ../homebrew-nomi/Formula/nomi.rb
   $ git -C ../homebrew-nomi commit -m "nomi v0.0.1" Formula/nomi.rb
   $ git -C ../homebrew-nomi push
   ```

   The template is `packaging/homebrew/nomi.rb`. Never type a checksum
   into the formula.
7. **The install scripts.** The site serves `scripts/install.sh` at
   `https://nomi-lang.org/install.sh` and `scripts/install.ps1` at
   `https://nomi-lang.org/install.ps1`: `make deploy-tour`, the site's
   build command, copies them to the site root. The deploy that publishes
   the release commit publishes them. Check that the served files are the
   tagged ones, and that install.ps1 is served as text, which `irm | iex`
   needs:

   ```console
   $ curl -fsSL https://nomi-lang.org/install.sh | diff - scripts/install.sh
   $ curl -fsSL https://nomi-lang.org/install.ps1 | diff - scripts/install.ps1
   $ curl -fsSI https://nomi-lang.org/install.ps1 | grep -i '^content-type: text/plain'
   ```
