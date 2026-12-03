#!/bin/sh
# Builds the instruction meter's Valgrind (crates/solid_scaling/README.md, "Valgrind") from its
# release tarball, the exact version below, into a prefix: CI (`scaling-cover`,
# `scaling-instructions.yml`, `scaling-report.yml`, on ubuntu-24.04-arm, the prefix cached by
# version and arch) and the arm64 recording container run this same script, so the pins'
# instruction counts are the same Valgrind's everywhere. The checksum is the tarball's, checked
# against the release's PGP signature (Mark J. Wielaard, key 28FF4B30A88D5523A7E2CBA20376A15C6FFC11CD)
# when the version was pinned. Needs curl, bzip2, a C toolchain and make (build-essential).
#
#   crates/solid_scaling/scripts/valgrind.sh /opt/valgrind   # then: export PATH=/opt/valgrind/bin:$PATH
set -eu
version=3.28.0
sha256=9f7a18d128f05d3a80fea53e6953f34aad7200a425ceaee46099a8a798a7dd9c
prefix=${1:?usage: valgrind.sh <prefix>}
if [ -x "$prefix/bin/valgrind" ] && [ "$("$prefix/bin/valgrind" --version)" = "valgrind-$version" ]; then
  echo "valgrind-$version already in $prefix"
  exit 0
fi
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
curl -sSfL "https://sourceware.org/pub/valgrind/valgrind-$version.tar.bz2" -o "$work/valgrind.tar.bz2"
echo "$sha256  $work/valgrind.tar.bz2" | sha256sum -c -
tar -xjf "$work/valgrind.tar.bz2" -C "$work"
cd "$work/valgrind-$version"
./configure --prefix="$prefix" >/dev/null
make -j"$(nproc)" >/dev/null
make install >/dev/null
"$prefix/bin/valgrind" --version
