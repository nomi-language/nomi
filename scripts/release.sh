#!/usr/bin/env bash
#
# Build the archives of a release of `nomi`.
#
# Usage:
#
#	scripts/release.sh [version] [step ...]
#
# `version` is the release's tag, vX.Y.Z or a prerelease of it, and defaults
# to the tag at HEAD. Name one such as v0.0.0-dryrun to try the build. The
# steps run in the order they are given:
#
#	parts        what is the same for every platform: the engine's three
#	             WebAssembly modules, and the two editor extensions that are
#	             built, all into parts/, and the archive of the modules
#	<triple>     the two archives of one platform, from the parts and a build
#	             for that triple of cargo's
#	checksums    the SHA-256 of every archive of the release, and the Homebrew
#	             formula, once all the archives are there
#
# With no step it runs `parts` and this machine's triple, and writes the
# checksums of the archives that are there, which `nomi upgrade` and
# scripts/install.sh can install from.
#
# Everything is written in dist/, or in the directory $NOMI_RELEASE_DIST names:
#
#	nomi_<version>_<os>_<arch>.tar.gz          nomi, nomi-engine, nomi-engine-compiler
#	                                           and the three modules
#	nomi_<version>_<os>_<arch>_engines.tar.gz  nomi-engine and nomi-engine-compiler
#	nomi_<version>_wasip1_wasm_engines.tar.gz  the three modules
#	nomi_<version>_checksums.txt
#	nomi.rb                                    the Homebrew formula
#
# An executable for Windows ends in .exe, and its archives are .tar.gz too.
# rust/nomi-compile/src/release.rs reads these names: `nomi build` for another
# platform downloads that platform's _engines archive, and `nomi upgrade` the
# archive with `nomi`. No archive holds a directory.
#
# `nomi` is built with NOMI_BUILD_RELEASE, which makes it that release:
# `nomi --version` names it, a build downloads engines from it, and the
# packages under lib/ are taken at it. It carries the VS Code extension and
# the Zed extension's WebAssembly, which `nomi editor install` writes.
#
# What a machine needs:
#
#	parts        rustup's wasm32-wasip1 target for the modules and
#	             wasm32-wasip2 for the Zed extension, and Node 22+ with npm for
#	             the VS Code extension. NOMI_BUILD_VSIX and NOMI_BUILD_ZED_WASM
#	             each name an extension that is built already, which is taken
#	             in place of building it.
#	macOS        the triple's rustup target and Xcode's command line tools,
#	             which build for both processors
#	Linux        the triple's rustup target and a musl C compiler for its
#	             processor (musl-tools on Debian and Ubuntu). The executables are
#	             static, so they and what `nomi build` writes with them run on
#	             any Linux of that processor.
#	Windows      the triple's rustup target, Visual Studio's C++ build tools,
#	             the bash that Git for Windows installs, and a checkout made
#	             with core.autocrlf false, since `nomi` carries the sources of
#	             std as they are checked out. The C runtime is linked in, so
#	             the executables need no library that Windows lacks.
#
# It makes no tag and pushes nothing. scripts/release-tags.sh makes the tag.

set -euo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
target_dir="${CARGO_TARGET_DIR:-$repo_root/rust/target}"

# The platforms of a release: cargo's triple, and what the archives call it.
platforms=(
	"aarch64-apple-darwin darwin_arm64"
	"x86_64-apple-darwin darwin_amd64"
	"x86_64-unknown-linux-musl linux_amd64"
	"aarch64-unknown-linux-musl linux_arm64"
	"x86_64-pc-windows-msvc windows_amd64"
)
modules=(nomi-engine.wasm nomi_engine_reactor.wasm nomi-engine-web.wasm)
extensions=(nomi.vsix extension.wasm)

# Nothing the linkers write is read by a user, and it is half the size.
export CARGO_PROFILE_RELEASE_STRIP=symbols
export CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS="-C target-feature=+crt-static"
# macOS's tar would add a file of each file's attributes.
export COPYFILE_DISABLE=1

fail() {
	echo "release.sh: $1" >&2
	exit 1
}

# platform_of prints what the archives call the triple $1.
platform_of() {
	local platform
	for platform in "${platforms[@]}"; do
		if [ "${platform%% *}" = "$1" ]; then
			echo "${platform##* }"
			return 0
		fi
	done
	return 1
}

# host_triple prints the triple a release is built with for this machine.
host_triple() {
	rustc -vV | sed -n 's/^host: //p' | sed 's/-linux-gnu$/-linux-musl/'
}

build() {
	cargo build --release --locked --manifest-path "$repo_root/rust/Cargo.toml" --target-dir "$target_dir" "$@"
}

# pack writes the archive of $2 in the directory $1, whose files are named.
pack() {
	local dir="$1" archive="nomi_${version}_$2.tar.gz"
	shift 2
	tar -czf "$dist_dir/$archive" -C "$dir" "$@"
	echo "wrote $archive"
}

build_parts() {
	mkdir -p "$parts_dir"
	if [ -z "${NOMI_BUILD_VSIX:-}" ]; then
		npm --prefix "$repo_root/editors/vscode" ci
		npm --prefix "$repo_root/editors/vscode" run package
	fi
	cp "${NOMI_BUILD_VSIX:-$repo_root/editors/vscode/nomi.vsix}" "$parts_dir/nomi.vsix"
	if [ -z "${NOMI_BUILD_ZED_WASM:-}" ]; then
		cargo build --release --locked --target wasm32-wasip2 --target-dir "$target_dir/zed" \
			--manifest-path "$repo_root/editors/zed/Cargo.toml"
	fi
	cp "${NOMI_BUILD_ZED_WASM:-$target_dir/zed/wasm32-wasip2/release/zed_nomi.wasm}" "$parts_dir/extension.wasm"
	build --target wasm32-wasip1 -p nomi-vm -p nomi-reactor -p nomi-page
	local module
	for module in "${modules[@]}"; do
		cp "$target_dir/wasm32-wasip1/release/$module" "$parts_dir/$module"
		chmod 644 "$parts_dir/$module"
	done
	pack "$parts_dir" wasip1_wasm_engines "${modules[@]}"
}

build_platform() {
	local triple="$1" platform="$2" exe="" part name stage
	case "$platform" in windows_*) exe=".exe" ;; esac
	local engines=("nomi-engine$exe" "nomi-engine-compiler$exe")
	for part in "${modules[@]}" "${extensions[@]}"; do
		[ -s "$parts_dir/$part" ] || fail "$parts_dir holds no $part; run the parts step first"
	done
	NOMI_BUILD_RELEASE="$version" \
		NOMI_BUILD_VSIX="$parts_dir/nomi.vsix" \
		NOMI_BUILD_ZED_WASM="$parts_dir/extension.wasm" \
		build --target "$triple" -p nomi-cli -p nomi-vm -p nomi-compile

	stage="$work_dir/$platform"
	mkdir "$stage"
	cp "$target_dir/$triple/release/nomi-rs$exe" "$stage/nomi$exe"
	for name in "${engines[@]}"; do
		cp "$target_dir/$triple/release/$name" "$stage/$name"
	done
	chmod 755 "$stage"/*
	for name in "${modules[@]}"; do
		cp "$parts_dir/$name" "$stage/$name"
	done
	check_version "$stage/nomi$exe" "$triple" "$platform"
	pack "$stage" "${platform}_engines" "${engines[@]}"
	pack "$stage" "$platform" "nomi$exe" "${engines[@]}" "${modules[@]}"
}

# check_version holds the `nomi` at $1 to the release, the commit and the
# platform that it was built for, when this machine is that platform.
check_version() {
	if [ "$(host_triple)" != "$2" ]; then
		echo "$2 is not this machine, so its nomi was not run"
		return 0
	fi
	local said want commit
	commit="$(git -C "$repo_root" rev-parse HEAD)"
	want="nomi $version (${commit:0:12}, ${3/_//})"
	said="$("$1" --version)"
	said="${said%%$'\n'*}"
	# Only the release itself has to be of a tree with nothing changed.
	if [ "$at_tag" = false ]; then
		said="${said/-dirty,/,}"
	fi
	[ "$said" = "$want" ] || fail "the nomi for $2 says it is '$said', not '$want'; is the tree clean?"
}

sha256() {
	if command -v sha256sum >/dev/null 2>&1; then
		sha256sum "$@"
	else
		shasum -a 256 "$@"
	fi
}

# write_checksums writes the sum of each archive of this version that is there.
write_checksums() {
	(cd "$dist_dir" && sha256 "./nomi_${version}_"*.tar.gz >"$sums")
	echo "wrote $sums"
	cat "$dist_dir/$sums"
}

# finish writes the checksums of a release, which has every archive.
finish() {
	local platform name missing=""
	for platform in "${platforms[@]}" "wasm wasip1_wasm"; do
		platform="${platform##* }"
		for name in "$platform" "${platform}_engines"; do
			[ "$name" != wasip1_wasm ] || continue
			name="nomi_${version}_$name.tar.gz"
			[ -s "$dist_dir/$name" ] || missing="$missing $name"
		done
	done
	[ -z "$missing" ] || fail "$dist_dir lacks$missing"
	write_checksums
	# The tap repository holds the formula; it is no file of the release.
	"$repo_root/scripts/homebrew-formula.sh" "$version" "$dist_dir/$sums" >"$dist_dir/nomi.rb"
	echo "wrote nomi.rb"
}

version=""
case "${1:-}" in
v[0-9]*)
	version="$1"
	shift
	;;
*)
	version="$(git -C "$repo_root" describe --tags --exact-match 2>/dev/null)" ||
		fail "HEAD carries no tag; name the version first, such as v0.0.0-dryrun to try the build"
	;;
esac
# It checks the version, and the libraries that a release versions.
"$repo_root/scripts/release-tags.sh" "$version" >/dev/null

# Every step is known before the first runs.
for step in "$@"; do
	case "$step" in
	parts | checksums) ;;
	*) platform_of "$step" >/dev/null || fail "$step is no step: parts, checksums, or one of ${platforms[*]%% *}" ;;
	esac
done

at_tag=false
if git -C "$repo_root" tag --points-at HEAD | grep -qxF "$version"; then
	at_tag=true
fi
dist_dir="${NOMI_RELEASE_DIST:-$repo_root/dist}"
mkdir -p "$dist_dir"
dist_dir="$(cd "$dist_dir" && pwd)"
parts_dir="$dist_dir/parts"
sums="nomi_${version}_checksums.txt"
work_dir="$(mktemp -d)"
trap 'rm -rf "$work_dir"' EXIT

if [ "$#" -eq 0 ]; then
	host="$(host_triple)"
	platform="$(platform_of "$host")" || fail "a release has no archive for $host"
	build_parts
	build_platform "$host" "$platform"
	write_checksums
	exit 0
fi
for step in "$@"; do
	case "$step" in
	parts) build_parts ;;
	checksums) finish ;;
	*) build_platform "$step" "$(platform_of "$step")" ;;
	esac
done
