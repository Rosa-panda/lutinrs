import unittest

from check_device_log import CALLBACK, HARDWARE, MEDIA, UNSUPPORTED, InvalidEvidence, check


def line(body, *, pid=4722, tid=4722, tag="lutinrs-demo", priority="I"):
    return f"12-23 06:56:47.926 {pid:5d} {tid:5d} {priority} {tag}: {body}\r\n"


def sample(*, arch="aarch64", size=16384, hardware=HARDWARE):
    return [
        line(f"consumer_smoke::device: Independent consumer runtime api=35 arch={arch} page={size}"),
        line(f"consumer_smoke: {CALLBACK}"),
        line(f"consumer_smoke::media: {hardware}", tid=4747),
        line(f"consumer_smoke: {MEDIA}", tid=4747),
    ]


class ConsumerEvidence(unittest.TestCase):
    def test_matches_and_distinguishes_unsupported(self):
        self.assertIn("page=16384 hardware=matched", check(sample(), 4722, 35, "aarch64"))
        self.assertIn("hardware=unsupported", check(sample(hardware=UNSUPPORTED), 4722, 35, "aarch64"))
        self.assertIn("page=4096", check(sample(arch="x86_64", size=4096), 4722, 35, "x86_64", 4096))

    def test_other_process_cannot_complete_evidence(self):
        incomplete = sample()[:-1] + [line(MEDIA, pid=999, tid=1000)]
        self.assertIsNone(check(incomplete, 4722, 35, "aarch64"))

    def test_rejects_wrong_page_arch_or_api(self):
        for api, arch, page in [(36, "aarch64", None), (35, "x86_64", None), (35, "aarch64", 4096)]:
            with self.assertRaises(InvalidEvidence):
                check(sample(), 4722, api, arch, page)
        with self.assertRaises(InvalidEvidence):
            check(sample(size=12288), 4722, 35, "aarch64")

    def test_rejects_wrong_threads_and_duplicate_markers(self):
        for replacement in [line(MEDIA, tid=4755), line(MEDIA), line(CALLBACK, tid=4755)]:
            with self.assertRaises(InvalidEvidence):
                check(sample()[:-1] + [replacement], 4722, 35, "aarch64")
        with self.assertRaises(InvalidEvidence):
            check(sample() + [line(UNSUPPORTED, tid=4747)], 4722, 35, "aarch64")
        for duplicate in sample()[:2]:
            with self.assertRaisesRegex(InvalidEvidence, "duplicate or conflicting"):
                check(sample()[:2] + [duplicate] + sample()[2:], 4722, 35, "aarch64")

    def test_rejects_crash_even_if_success_markers_exist(self):
        for crash in [
            line("FATAL EXCEPTION: main", tag="AndroidRuntime", priority="E"),
            line("fatal signal", tag="libc", priority="F"),
            line("consumer_smoke: Independent consumer runtime evidence failed", priority="E"),
        ]:
            with self.assertRaises(InvalidEvidence):
                check(sample() + [crash], 4722, 35, "aarch64")


if __name__ == "__main__":
    unittest.main()
