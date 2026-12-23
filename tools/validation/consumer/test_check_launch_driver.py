"""Synthetic boundary checks; not Android runtime evidence."""
import base64
import unittest

from check_launch_driver import InvalidEvidence, validate


def evidence(pid):
    prefix = f"12-22 14:15:33.100 {pid}"
    records = [
        f"{prefix} {pid} I lutinrs-demo: Independent consumer runtime api=35 arch=x86_64 page=4096",
        f"{prefix} {pid} I lutinrs-demo: Android delivered Runnable.run() to Rust",
        f"{prefix} 91 I lutinrs-demo: Independent consumer verified limited BT.709 RGBA",
        f"{prefix} 91 I lutinrs-demo: Independent consumer verified hardware RGBA equivalence",
    ]
    return base64.b64encode("\n".join(records).encode()).decode()


def results():
    fields = {
        "lutinrs_driver_api": "35", "lutinrs_driver_arch": "x86_64", "lutinrs_driver_page": "4096",
        "lutinrs_launch1_pid": "200", "lutinrs_launch1_log": evidence(200),
        "lutinrs_launch2_pid": "201", "lutinrs_launch2_log": evidence(201),
    }
    return [f"INSTRUMENTATION_RESULT: {k}={v}" for k, v in fields.items()] + ["INSTRUMENTATION_CODE: -1"]


class SeparateLaunchResults(unittest.TestCase):
    def test_validates_both_raw_logs(self):
        self.assertEqual(len(validate(results(), 35, "x86_64", 4096)), 2)

    def test_no_acceptance_for_wrong_page_or_process_reuse(self):
        with self.assertRaises(InvalidEvidence):
            validate(results(), 35, "x86_64", 16384)
        report = results()
        report[5] = "INSTRUMENTATION_RESULT: lutinrs_launch2_pid=200"
        with self.assertRaises(InvalidEvidence):
            validate(report, 35, "x86_64", 4096)

    def test_requires_complete_unique_decodable_evidence(self):
        for invalid in (
            results()[:-1],
            results() + [results()[0]],
            [line if "launch2_log" not in line else "INSTRUMENTATION_RESULT: lutinrs_launch2_log=%%%" for line in results()],
            [line if "launch2_log" not in line else f"INSTRUMENTATION_RESULT: lutinrs_launch2_log={evidence(200)}" for line in results()],
        ):
            with self.subTest(invalid=invalid), self.assertRaises(InvalidEvidence):
                validate(invalid, 35, "x86_64", 4096)
