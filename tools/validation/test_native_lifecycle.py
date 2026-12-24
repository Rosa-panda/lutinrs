import unittest
from native_lifecycle import parse, settled, finished, input_finished


def line(event, instance, pid=123, tid=123):
    return f"12-22 07:00:00.001 {pid} {tid} I lutinrs-native: LutinRS direct NativeActivity {event} instance={instance}"


class LifecycleTests(unittest.TestCase):
    def test_initial_recreation_is_balanced(self):
        rows = [line(event, 1) for event in ["create","start","resume","pause","stop","destroy"]]
        rows += [line(event, 2) for event in ["create","start","resume","input queue","window"]]
        self.assertEqual(settled(parse("\n".join(rows))[123]), (2,2,1,0))
        rows += [line("pause",2),line("resume",2)]
        self.assertEqual(settled(parse("\n".join(rows))[123]), (2,2,2,1))

    def test_resource_diagnostic_does_not_enter_lifecycle_stream(self):
        diagnostic = line("resource qualifier matching verified", 2).replace(
            "LutinRS direct NativeActivity", "LutinRS native"
        )
        rows = [diagnostic] + [line(event, 2) for event in
                               ["create", "start", "resume", "input queue", "window"]]
        self.assertEqual(settled(parse("\n".join(rows))[123]), (2, 1, 1, 0))

    def test_unbalanced_does_not_pass(self):
        rows = [line(event,1) for event in ["create","start","resume"]]
        rows += [line(event,2) for event in ["create","start","resume","input queue","window"]]
        self.assertIsNone(settled(parse("\n".join(rows))[123]))

    def test_duplicate_and_wrong_thread_rejected(self):
        for rows in [[line("create",1),line("create",1)], [line("create",1,tid=124)], [line("window",1)]]:
            with self.assertRaises(ValueError):
                parse("\n".join(rows))

    def test_finish_requires_all_instances_destroyed(self):
        self.assertFalse(finished(parse(line("create",1))[123]))
        self.assertFalse(finished(parse("\n".join([line("create",1),line("destroy",1)]))[123]))
        self.assertTrue(finished(parse("\n".join([line("create",1),line("resume",1),line("finish requested",1),line("destroy",1)]))[123]))

    def test_input_finish_requires_matching_balanced_queue(self):
        start = ["create", "start", "resume", "input queue"]
        close = ["finish from input requested", "pause", "input queue destroyed", "stop", "destroy"]
        rows = [line(event, 2) for event in start + close]
        self.assertTrue(input_finished(parse("\n".join(rows))[123], 2))
        self.assertFalse(input_finished(parse("\n".join(rows))[123], 1))
        for malformed in [
            start + [event for event in close if event != "input queue destroyed"],
            start + ["input queue destroyed"] + close,
            start + ["input queue"] + close,
            start + close[:-1],
        ]:
            with self.subTest(malformed=malformed):
                parsed = parse("\n".join(line(event, 2) for event in malformed))
                self.assertFalse(input_finished(parsed[123], 2))


if __name__ == "__main__":
    unittest.main()
