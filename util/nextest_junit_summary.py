#!/usr/bin/env python3
# spell-checker:ignore junit classname
"""Render nextest JUnit reports as a GitHub job summary.

Usage:
    python3 util/nextest_junit_summary.py \
        --output "$GITHUB_STEP_SUMMARY" \
        "Unix tests=junit-unix.xml" "uucore tests=junit-uucore.xml"
"""

import argparse
import sys
import xml.etree.ElementTree as ET
from pathlib import Path


def _escape(text):
    return (text or "").replace("|", "\\|")


def parse_reports(suites):
    """Read (label, path) pairs and return per-suite test counts and failures."""
    results = []
    for label, path in suites:
        path = Path(path)
        result = {
            "label": label,
            "path": path,
            "produced": True,
            "tests": 0,
            "passed": 0,
            "failed": 0,
            "skipped": 0,
            "failures": [],
        }
        if not path.exists():
            result["produced"] = False
            results.append(result)
            continue
        try:
            root = ET.parse(path).getroot()
        except ET.ParseError as exc:
            raise ValueError(f"invalid JUnit report {path}: {exc}") from exc
        for case in root.iter("testcase"):
            result["tests"] += 1
            if case.find("skipped") is not None:
                result["skipped"] += 1
            elif case.find("failure") is not None or case.find("error") is not None:
                result["failed"] += 1
                name = "::".join(
                    filter(None, (case.get("classname"), case.get("name")))
                )
                result["failures"].append(name or "(unnamed test)")
            else:
                result["passed"] += 1
        results.append(result)
    return results


def render_markdown(reports):
    """Format parsed reports as Markdown suitable for $GITHUB_STEP_SUMMARY."""
    lines = [
        "## Test results",
        "",
        "| Suite | Tests | Passed | Failed | Skipped |",
        "| --- | ---: | ---: | ---: | ---: |",
    ]
    for report in reports:
        if not report["produced"]:
            lines.append(f"| {_escape(report['label'])} | - | - | - | - |")
            continue
        lines.append(
            f"| {_escape(report['label'])} | {report['tests']} | {report['passed']} "
            f"| {report['failed']} | {report['skipped']} |"
        )

    missing = [r["label"] for r in reports if not r["produced"]]
    if missing:
        lines.append("")
        for label in missing:
            lines.append(f"- {label}: report not produced")

    failed = [(r["label"], name) for r in reports for name in r["failures"]]
    if failed:
        lines.extend(["", "### Failed tests", ""])
        for label, name in failed:
            lines.append(f"- {_escape(label)}: `{_escape(name).replace('`', chr(39))}`")
    return "\n".join(lines) + "\n"


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", help="append the summary to this file")
    parser.add_argument(
        "suites",
        nargs="+",
        metavar="LABEL=PATH",
        help="a named JUnit report, e.g. 'Unix tests=junit-unix.xml'",
    )
    args = parser.parse_args(argv)

    suites = []
    for spec in args.suites:
        if "=" not in spec:
            parser.error(f"expected LABEL=PATH, got: {spec}")
        label, path = spec.split("=", 1)
        if not label:
            parser.error("suite label must not be empty")
        suites.append((label, Path(path)))

    summary = render_markdown(parse_reports(suites))
    if args.output:
        with open(args.output, "a") as f:
            f.write(summary)
    else:
        sys.stdout.write(summary)
    return 0


if __name__ == "__main__":
    sys.exit(main())
