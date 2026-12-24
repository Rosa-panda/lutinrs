"""Strict per-Activity lifecycle parser for disposable NativeActivity fixture.

Android can legitimately recreate on the initial configuration before a
window is attached. Require balanced instances and exactly one settled live
instance, not an aggregate create count of one.
"""
import argparse
import re
import sys
from collections import defaultdict

PREFIX = "LutinRS direct NativeActivity "
LINE = re.compile(
    r"^\S+\s+\S+\s+(\d+)\s+(\d+)\s+I\s+lutinrs-native:\s+"
    r"LutinRS direct NativeActivity (.+) instance=(\d+)$"
)
EVENTS = {
    "create", "start", "resume", "pause", "stop", "destroy", "window",
    "input queue", "input queue destroyed", "save", "finish requested",
    "finish from input requested", "frame rate hint applied and cleared",
}


def parse(text):
    processes = defaultdict(dict)
    for line in text.splitlines():
        if PREFIX not in line:
            continue
        match = LINE.match(line)
        if not match:
            raise ValueError("malformed lifecycle fixture marker")
        pid, tid, event, instance = match.groups()
        if tid != pid or event not in EVENTS:
            raise ValueError("lifecycle event did not run on main thread")
        instance = int(instance)
        if instance <= 0:
            raise ValueError("invalid instance identity")
        seen = processes[int(pid)].setdefault(instance, [])
        if event == "create":
            if seen:
                raise ValueError("duplicate instance creation")
        elif not seen or seen[0] != "create" or "destroy" in seen:
            raise ValueError("event outside the matching instance lifetime")
        seen.append(event)
    return processes


def settled(process):
    live = [(ident, events) for ident, events in process.items() if "destroy" not in events]
    if len(live) != 1:
        return None
    ident, events = live[0]
    if ident != max(process):
        return None
    if not {"create", "start", "resume", "window", "input queue"}.issubset(events):
        return None
    return ident, len(process), events.count("resume"), events.count("pause")


def finished(process):
    return bool(process) and all(events.count("create") == 1 and events.count("destroy") == 1 for events in process.values()) and any("finish requested" in events for events in process.values())


def input_finished(process, instance):
    events = process.get(instance, [])
    if any("destroy" not in lifetime for lifetime in process.values()):
        return False
    if events.count("finish from input requested") != 1 or events[-1:] != ["destroy"]:
        return False
    bound = False
    finishing = False
    detached_after_finish = False
    for event in events:
        if event == "input queue":
            if bound or finishing:
                return False
            bound = True
        elif event == "finish from input requested":
            if not bound:
                return False
            finishing = True
        elif event == "input queue destroyed":
            if not bound:
                return False
            bound = False
            detached_after_finish = finishing
    return detached_after_finish and not bound


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("mode", choices=["settled", "finished", "input-finished", "pids"])
    parser.add_argument("pid", type=int, help="expected PID, or old PID for finished")
    parser.add_argument("--instance", type=int)
    parser.add_argument("--exclude", default="", help="comma-separated already-observed PIDs")
    args = parser.parse_args()
    try:
        processes = parse(sys.stdin.read())
        if args.mode == "pids":
            print(",".join(str(pid) for pid in sorted(processes)))
            return 0
        if args.mode == "settled":
            result = settled(processes.get(args.pid, {}))
            if result:
                print(*result)
                return 0
        elif args.mode == "input-finished":
            if args.instance is not None and input_finished(processes.get(args.pid, {}), args.instance):
                return 0
        else:
            excluded = {int(item) for item in args.exclude.split(",") if item}
            excluded.add(args.pid)
            for pid, process in sorted(processes.items(), reverse=True):
                if pid not in excluded and finished(process):
                    print(pid)
                    return 0
    except ValueError as error:
        print(error, file=sys.stderr)
    return 1


if __name__ == "__main__":
    sys.exit(main())
