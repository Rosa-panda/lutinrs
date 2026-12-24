# App-owned job pending reason

From API 34, pass the exact app-owned JobScheduler reference to
`Env::app_job_pending_reason`. This respects namespaces: identical IDs
in different scheduler instances need not refer to the same job.
Android reports one reason at the instant of the query. Missing,
executing, undefined and unrecognized results are distinct and raw
integers round-trip. A pending result is not an ETA or a complete list
of constraints. Pre-34 returns None. The library never schedules,
enumerates, cancels or changes policy.

The disposable API 35 fixture schedules a delayed, non-persisted
no-op job under one test namespace, compares the native and Java SDK
queries, checks missing and same ID in the default namespace, and
cancels only that test job. It does not verify execution timing.

References: [Android JobScheduler](https://developer.android.com/reference/android/app/job/JobScheduler)
and [AOSP JobScheduler service](https://android.googlesource.com/platform/frameworks/base/+/refs/heads/main/apex/jobscheduler/service/java/com/android/server/job/JobSchedulerService.java).
