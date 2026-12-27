#!/bin/bash -e
ver="9.13"
# for reproducibility
backport_commit=fe71ff3d6f8a8e1c512883c4153ec629a5e4cb2d
repo=https://github.com/coreutils/coreutils
curl -fL "${repo}/releases/download/v${ver}/coreutils-${ver}.tar.xz" | tar --strip-components=1 -xJf -

# TODO: stop backporting tests at GNU coreutils > $ver
backport=(
  misc/coreutils.sh # coreutils --list typo fails
  misc/sleep.sh # sleep -- fails
)
for f in "${backport[@]}"
  do curl -fL https://raw.githubusercontent.com/coreutils/coreutils/${backport_commit}/tests/$f > tests/$f
done

# A test that does not exist in $ver at all is absent from its test list, so
# `make check` would silently never run it.  Register those in both the automake
# input and the generated Makefile.in: configure derives Makefile from the
# latter, and build-gnu.sh deliberately keeps automake from re-running.
for f in "${backport[@]}"; do
  grep -qF "tests/$f" tests/local.mk ||
    sed -i "s|^all_tests =.*|&\n  tests/$f\t\t\t\t\\\\|" tests/local.mk
  grep -qF "tests/$f" Makefile.in ||
    sed -i "s|^all_tests =.*|&\n  tests/$f\t\t\t\t\\\\|" Makefile.in
done

# Tests that master moved or rewrote: the $ver copy expects the old behavior and
# contradicts its backported replacement, so drop it from the test lists.
superseded=(
)
for f in "${superseded[@]}"; do
  sed -i "\|^  tests/${f}[[:space:]]|d" tests/local.mk Makefile.in
done
