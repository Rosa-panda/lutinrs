#!/usr/bin/env python3
"""Validate two consumer receipts from standalone instrumentation output."""
import argparse
import base64
import binascii
from pathlib import Path
import re
import sys

from check_device_log import LINE, check, InvalidEvidence

KEYS = {
    "lutinrs_driver_api", "lutinrs_driver_arch", "lutinrs_driver_page",
    "lutinrs_launch1_pid", "lutinrs_launch1_log",
    "lutinrs_launch2_pid", "lutinrs_launch2_log",
}


def validate(lines, api, arch, page=None, visible_frame=False):
    expected_keys = KEYS | ({"lutinrs_launch1_visible", "lutinrs_launch2_visible"} if visible_frame else set())
    fields = {}
    statuses = []
    for line in lines:
        line = line.rstrip("\r\n")
        if line.startswith("INSTRUMENTATION_CODE: "):
            statuses.append(line.removeprefix("INSTRUMENTATION_CODE: "))
        if not line.startswith("INSTRUMENTATION_RESULT: "):
            continue
        key, _, value = line.removeprefix("INSTRUMENTATION_RESULT: ").partition("=")
        if key == "lutinrs_driver_error":
            raise InvalidEvidence("standalone driver reported failure")
        if key not in expected_keys:
            continue
        if key in fields:
            raise InvalidEvidence("duplicate driver field: " + key)
        fields[key] = value
    if fields.keys() != expected_keys or statuses != ["-1"]:
        raise InvalidEvidence("incomplete standalone instrumentation result")
    actual_page = fields["lutinrs_driver_page"]
    if not re.fullmatch(r"[1-9][0-9]{3,7}", actual_page):
        raise InvalidEvidence("invalid shell page size")
    actual_page = int(actual_page)
    if (fields["lutinrs_driver_api"] != str(api) or fields["lutinrs_driver_arch"] != arch
            or (page is not None and page != actual_page)):
        raise InvalidEvidence("driver shell and expected device identity disagree")
    pids = [fields[f"lutinrs_launch{i}_pid"] for i in (1, 2)]
    if len(set(pids)) != 2 or not all(re.fullmatch(r"[1-9][0-9]{0,8}", pid) for pid in pids):
        raise InvalidEvidence("expected two distinct positive launch PIDs")
    receipts = []
    for i, pid in enumerate(pids, start=1):
        encoded = fields[f"lutinrs_launch{i}_log"]
        if len(encoded) > 16 * 1024:
            raise InvalidEvidence("encoded logs exceeded their bound")
        try:
            content = base64.b64decode(encoded, validate=True).decode("utf-8")
        except (binascii.Error, UnicodeError) as exc:
            raise InvalidEvidence("invalid encoded log receipt") from exc
        result = check(content.splitlines(), int(pid), api, arch, actual_page)
        if result is None:
            raise InvalidEvidence(f"launch {i} has incomplete original consumer evidence")
        if visible_frame:
            if fields[f"lutinrs_launch{i}_visible"] != "app-owned stripe observed":
                raise InvalidEvidence(f"launch {i} lacks a foreground stripe observation")
            submitted = any(
                line and line[1] == pid and line[2] == pid and line[3] == "I"
                and line[4].rstrip() == "lutinrs-demo"
                and re.fullmatch(
                    r"(?:consumer_smoke: )?Native first-frame submitted surface=Created "
                    r"width=[1-9][0-9]* height=[1-9][0-9]*", line[5]
                )
                for line in map(LINE.fullmatch, content.splitlines())
            )
            if not submitted:
                raise InvalidEvidence(f"launch {i} lacks a same-PID main-thread first post")
            result += " visible=matched"
        receipts.append(result)
    return receipts


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--api", required=True, type=int)
    parser.add_argument("--arch", required=True, choices=("aarch64", "x86_64"))
    parser.add_argument("--page", type=int)
    parser.add_argument("--visible-frame", action="store_true")
    parser.add_argument("log", type=Path)
    args = parser.parse_args()
    if args.api < 35:
        parser.error("requires Android API 35+")
    try:
        with args.log.open(encoding="utf-8") as source:
            for receipt in validate(source, args.api, args.arch, args.page, args.visible_frame):
                print(receipt)
    except (InvalidEvidence, OSError) as exc:
        print(f"standalone launch evidence rejected: {exc}", file=sys.stderr)
        sys.exit(1)
    if args.visible_frame:
        print("Standalone driver verified two separate visible direct-consumer process launches.")
    else:
        print("Standalone driver verified two unmodified direct-consumer launches.")
