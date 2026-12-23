#!/usr/bin/env python3
"""Check a single known consumer process in Android logcat -v threadtime."""
import argparse
from pathlib import Path
import re
import sys

LINE = re.compile(
    r"^\d{2}-\d{2}\s+\d{2}:\d{2}:\d{2}\.\d+\s+([0-9]+)\s+([0-9]+)"
    r"\s+([VDIWEF])\s+([^:]+): (.*)$"
)
RUNTIME = re.compile(r"Independent consumer runtime api=([0-9]{1,3}) arch=([a-z0-9_]+) page=([0-9]{1,8})")
PREFIX = "Independent consumer "
CALLBACK = "Android delivered Runnable.run() to Rust"
MEDIA = PREFIX + "verified limited BT.709 RGBA"
HARDWARE = PREFIX + "verified hardware RGBA equivalence"
UNSUPPORTED = PREFIX + "hardware RGBA is unsupported"

class InvalidEvidence(ValueError):
    """Explicit failure, contradictory data, or a result from the wrong process."""

def check(lines, pid, api, arch, page=None):
    observed = {}
    for line in lines:
        match = LINE.fullmatch(line.rstrip("\r\n"))
        if not match or match[1] != str(pid):
            continue
        _, tid, priority, tag, body = match.groups()
        tag = tag.rstrip()
        if ((tag == "AndroidRuntime" and "FATAL EXCEPTION" in body)
                or (tag == "libc" and priority == "F")):
            raise InvalidEvidence("consumer process crashed")
        if tag != "lutinrs-demo":
            continue
        if priority in {"E", "F"}:
            raise InvalidEvidence("consumer reported an error")
        for module in ("consumer_smoke::device: ", "consumer_smoke::media: ", "consumer_smoke: "):
            if body.startswith(module):
                body = body[len(module):]
                break
        runtime = RUNTIME.fullmatch(body)
        if runtime:
            key = "runtime"
            api_text, found_arch, page_text = runtime.groups()
            size = int(page_text)
            if (int(api_text) != api
                    or found_arch != arch or size < 4096 or size & (size - 1)
                    or (page is not None and page != size)):
                raise InvalidEvidence("unexpected API, architecture or process page size")
            if tid != str(pid):
                raise InvalidEvidence("runtime evidence was not emitted on the main thread")
            observed["page"] = size
        elif body == CALLBACK:
            key = "callback"
            if tid != str(pid):
                raise InvalidEvidence("bridge callback was not on the main thread")
        elif body in {MEDIA, HARDWARE, UNSUPPORTED}:
            key = "media" if body == MEDIA else "hardware"
            if tid == str(pid):
                raise InvalidEvidence("media work was on the main thread")
        else:
            continue
        if key in observed:
            raise InvalidEvidence(f"duplicate or conflicting {key} marker")
        observed[key] = (tid, body)
    if not {"runtime", "callback", "media", "hardware"}.issubset(observed):
        return None
    if observed["media"][0] != observed["hardware"][0]:
        raise InvalidEvidence("media and hardware evidence came from different workers")
    hw = "matched" if observed["hardware"][1] == HARDWARE else "unsupported"
    return f"pid={pid} api={api} arch={arch} page={observed['page']} hardware={hw}"

def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--pid", required=True, type=int)
    parser.add_argument("--api", required=True, type=int)
    parser.add_argument("--arch", required=True, choices=("aarch64", "x86_64"))
    parser.add_argument("--page", type=int, help="independently observed page size when available")
    parser.add_argument("log", nargs="?", type=Path, help="logcat threadtime file; default stdin")
    args = parser.parse_args()
    if args.pid <= 0 or args.api < 35:
        parser.error("expected a positive process ID and API 35+")
    try:
        if args.log is None:
            result = check(sys.stdin, args.pid, args.api, args.arch, args.page)
        else:
            with args.log.open(encoding="utf-8", errors="replace") as source:
                result = check(source, args.pid, args.api, args.arch, args.page)
    except (InvalidEvidence, OSError) as error:
        print(f"consumer evidence rejected: {error}", file=sys.stderr)
        return 2
    if result is None:
        return 1  # Incomplete capture, which the live emulator may poll.
    print(f"Independent consumer evidence verified: {result}")
    return 0

if __name__ == "__main__":
    raise SystemExit(main())
