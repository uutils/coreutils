#!/bin/sh
# spell-checker:ignore testname runtest busybox toybox SHOWSKIP TESTDIR
# shellcheck disable=SC2016 # the hooks are code for the harness, expanded there
# Make the BusyBox or Toybox test harness skip the cases listed in
# util/<suite>-disabled-tests.txt: they are reported as skipped instead of run.
#
# Usage: util/disable-suite-tests.sh busybox|toybox <extracted source dir>
# Safe to run more than once on the same tree.

set -e

suite=$1
src=$2
list=$(cd "$(dirname "$0")" && pwd)/$suite-disabled-tests.txt
[ -f "$list" ] || {
    echo "$0: $list not found" >&2
    exit 1
}

# Insert line $3 into file $1 before (i) or after (a) the line matching $2,
# failing loudly if upstream changed the harness and the line is gone.
hook() {
    grep -q "$2" "$1" || {
        echo "$0: cannot find where to hook $1" >&2
        exit 1
    }
    sed -i "\\|$2|$4\\
$3" "$1"
}

case $suite in
    busybox)
        harness=$src/testsuite/testing.sh
        grep -q '^uu_disabled()' "$harness" && exit 0
        # new-style cases: testing "name" ...
        hook "$harness" '^  \$ECHO -ne "\$3" > expected$' \
            '  if uu_disabled "$NAME"; then echo "SKIPPED: $NAME (disabled)"; return 0; fi' i
        # old-style cases: one file per case, named after the file
        hook "$src/testsuite/runtest" '^	testname="\${testname##\*/}" # take basename$' \
            '	if uu_disabled "$testname"; then echo "SKIPPED: $testname (disabled)"; return 0; fi' a
        ;;
    toybox)
        harness=$src/scripts/runtest.sh
        grep -q '^uu_disabled()' "$harness" && exit 0
        # "... disabled" at the end of the line is what the CI counts as a skip
        hook "$harness" '^  echo -ne "\$3" > "\$TESTDIR"/expected$' \
            '  if uu_disabled "$NAME"; then printf "%s\\n" "$SHOWSKIP: $NAME: disabled"; return 0; fi' i
        ;;
    *)
        echo "usage: $0 busybox|toybox <source dir>" >&2
        exit 1
        ;;
esac

cat >>"$harness" <<EOF

# uutils: is "\$1" listed in $list?
uu_disabled()
{
	sed -e 's/ # .*//' -e '/^#/d' "$list" | grep -qxF -- "\$1"
}
EOF
