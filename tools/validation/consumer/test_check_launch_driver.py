"""Synthetic boundary checks; not Android runtime evidence."""
import base64
import unittest

from check_launch_driver import InvalidEvidence, validate


def evidence(pid, visible=False, wrong_thread=False):
    prefix = f"12-22 14:15:33.100 {pid}"
    records = [
        f"{prefix} {pid} I lutinrs-demo: Independent consumer runtime api=35 arch=x86_64 page=4096",
        f"{prefix} {pid} I lutinrs-demo: Android delivered Runnable.run() to Rust",
        f"{prefix} 91 I lutinrs-demo: Independent consumer verified limited BT.709 RGBA",
        f"{prefix} 91 I lutinrs-demo: Independent consumer verified hardware RGBA equivalence",
    ]
    if visible:
        thread = 91 if wrong_thread else pid
        records.append(f"{prefix} {thread} I lutinrs-demo: Native first-frame submitted surface=Created width=100 height=200")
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

    def test_visible_requires_matching_observation_and_main_thread_post(self):
        def visible_rows(wrong=False):
            rows = [line for line in results() if "_log=" not in line]
            for index, pid in [(1, 200), (2, 201)]:
                rows.append(f"INSTRUMENTATION_RESULT: lutinrs_launch{index}_log={evidence(pid, True, wrong and index == 1)}")
                rows.append(f"INSTRUMENTATION_RESULT: lutinrs_launch{index}_visible=app-owned stripe observed")
            return rows
        self.assertTrue(all("visible=matched" in row for row in validate(visible_rows(), 35, "x86_64", 4096, True)))
        with self.assertRaises(InvalidEvidence):
            validate(results(), 35, "x86_64", 4096, True)
        with self.assertRaises(InvalidEvidence):
            validate(visible_rows(True), 35, "x86_64", 4096, True)
