#!/bin/bash -e
ver="9.13"
# for reproducibility
backport_commit=36ebb9cb87718e75245968403beadc6e6aeed41d
repo=https://github.com/coreutils/coreutils
curl -L "${repo}/releases/download/v${ver}/coreutils-${ver}.tar.xz" | tar --strip-components=1 -xJf -

# TODO stop backporting tests at GNU coreutils > $ver
backport=(
  cat/splice.sh
)
for f in "${backport[@]}"
  do curl -L https://raw.githubusercontent.com/coreutils/coreutils/${backport_commit}/tests/$f > tests/$f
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
