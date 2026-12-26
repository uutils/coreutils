#!/usr/bin/env python3
# spell-checker:ignore junit uu
"""Tests for util/nextest_junit_summary.py."""

import os
import tempfile
import unittest

from util.nextest_junit_summary import main, parse_reports, render_markdown

PASSING_SUITE = """<?xml version="1.0" encoding="UTF-8"?>
<testsuites name="nextest-run" tests="2" failures="0">
  <testsuite name="uu_echo::tests" tests="2">
    <testcase name="test_echo" classname="uu_echo::tests" />
    <testcase name="test_nl" classname="uu_echo::tests" />
  </testsuite>
</testsuites>
"""

FAILING_SUITE = """<?xml version="1.0" encoding="UTF-8"?>
<testsuites name="nextest-run" tests="3" failures="1">
  <testsuite name="uu_ls::tests" tests="3" failures="1">
    <testcase name="test_pass" classname="uu_ls::tests" />
    <testcase name="test_fail|pipe" classname="uu_ls::tests">
      <failure type="test failure">assertion failed</failure>
    </testcase>
    <testcase name="test_skip" classname="uu_ls::tests">
      <skipped />
    </testcase>
  </testsuite>
</testsuites>
"""


class NextestJunitSummaryTests(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.failing = os.path.join(self.tmp.name, "junit-unix.xml")
        self.passing = os.path.join(self.tmp.name, "junit-uucore.xml")
        with open(self.failing, "w") as f:
            f.write(FAILING_SUITE)
        with open(self.passing, "w") as f:
            f.write(PASSING_SUITE)

    def test_counts_and_failed_test_names(self):
        reports = parse_reports(
            [("Unix tests", self.failing), ("uucore tests", self.passing)]
        )
        md = render_markdown(reports)
        self.assertIn("| Unix tests | 3 | 1 | 1 | 1 |", md)
        self.assertIn("| uucore tests | 2 | 2 | 0 | 0 |", md)
        self.assertIn("uu_ls::tests::test_fail\\|pipe", md)
        self.assertNotIn("test_pass`", md)

    def test_missing_report_is_visible(self):
        missing = os.path.join(self.tmp.name, "missing.xml")
        reports = parse_reports(
            [("Unix tests", missing), ("uucore tests", self.passing)]
        )
        md = render_markdown(reports)
        self.assertIn("Unix tests: report not produced", md)
        self.assertIn("| uucore tests | 2 | 2 | 0 | 0 |", md)

    def test_all_reports_missing_still_renders(self):
        reports = parse_reports(
            [("Unix tests", os.path.join(self.tmp.name, "none.xml"))]
        )
        md = render_markdown(reports)
        self.assertIn("report not produced", md)
        self.assertNotIn("### Failed tests", md)

    def test_malformed_report_raises(self):
        broken = os.path.join(self.tmp.name, "broken.xml")
        with open(broken, "w") as f:
            f.write("<testsuites><testsuite>")
        with self.assertRaises(ValueError) as ctx:
            parse_reports([("Unix tests", broken)])
        self.assertIn(broken, str(ctx.exception))

    def test_cli_appends_to_output_file(self):
        output = os.path.join(self.tmp.name, "summary.md")
        with open(output, "w") as f:
            f.write("# Existing summary\n")
        rc = main(
            [
                "--output",
                output,
                "Unix tests=" + self.failing,
                "uucore tests=" + self.passing,
            ]
        )
        self.assertEqual(rc, 0)
        with open(output) as f:
            content = f.read()
        self.assertTrue(content.startswith("# Existing summary\n"))
        self.assertIn("| uucore tests | 2 | 2 | 0 | 0 |", content)

    def test_cli_requires_suite_argument(self):
        with self.assertRaises(SystemExit) as ctx:
            main([])
        self.assertEqual(ctx.exception.code, 2)


if __name__ == "__main__":
    unittest.main()
