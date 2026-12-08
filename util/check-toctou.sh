#!/bin/bash
#
# spell-checker:ignore mknod mknodat fchmod fchmodat mkfifoat strace newfstatat statx lstat CREAT FDCWD headtest
#
# TOCTOU (time-of-check / time-of-use) verification.
#
# These strace-based checks assert that utilities do not split a
# security-sensitive operation across two path-based syscalls (e.g. a
# stat() before open() that an attacker can race). The companion
# script check-safe-traversal.sh covers a different concern: that
# recursive walkers use the openat() family rather than re-resolving
# multi-component paths during traversal.
#

set -e

echo "=== TOCTOU Verification ==="

# shellcheck disable=SC2034  # read by check-common.sh once sourced
CHECK_UTILS="touch head"
. "$(dirname "${BASH_SOURCE[0]}")/check-common.sh"

cd "$TEMP_DIR"

# Test touch - creating a file must use O_CREAT but never O_TRUNC, so that a
# symlink planted in the metadata-check/open race window (#10019) is not
# truncated. This observes the flags directly, which integration tests cannot.
if touch_cmd=$(util_cmd touch); then
    echo ""
    echo "Testing touch (create_no_truncate)..."
    strace -f -e trace=openat -o strace_touch_create.log $touch_cmd test_touch_new 2>/dev/null || true
    cat strace_touch_create.log
    if ! grep -q 'openat(.*test_touch_new.*O_CREAT' strace_touch_create.log; then
        fail_immediately "touch did not create test_touch_new via openat(O_CREAT)"
    fi
    if grep 'test_touch_new' strace_touch_create.log | grep -q 'O_TRUNC'; then
        fail_immediately "touch opened the target with O_TRUNC - vulnerable to truncating a symlink target (#10019)"
    fi
    echo "✓ touch creates with O_CREAT and without O_TRUNC"
    rm -f test_touch_new
fi

# Test head - the is-a-directory check must derive from the already-open
# descriptor (fstat/statx on the fd), not from a separate path-based stat
# performed before the open. A path stat followed by an open is a TOCTOU
# window (#11972): the object named by the path can be swapped in between.
if head_cmd=$(util_cmd head); then
    echo ""
    echo "Testing head (fstat_after_open)..."
    echo "headtest" > test_head_file.txt
    strace -f -e trace=openat,fstat,newfstatat,statx,stat,lstat \
        -o strace_head_metadata.log $head_cmd -c 4 test_head_file.txt 2>/dev/null || true
    cat strace_head_metadata.log
    if ! grep -q 'openat(AT_FDCWD, "test_head_file.txt"' strace_head_metadata.log; then
        fail_immediately "head did not open test_head_file.txt via openat"
    fi
    # The filename should appear only in the openat; any stat-family call naming
    # the path means head stat'd it before opening - the TOCTOU window.
    if grep '"test_head_file.txt"' strace_head_metadata.log | grep -qv 'openat('; then
        fail_immediately "head stat'd the path before opening it - TOCTOU window (#11972); metadata must come from the open descriptor"
    fi
    echo "✓ head reads metadata from the open descriptor, not a path stat"
    rm -f test_head_file.txt
fi

echo ""
echo "✓ TOCTOU verification completed"
