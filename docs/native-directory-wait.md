# Wait for a specific app-owned directory entry

Use a dedicated `NativeDirectoryWatch` and
`wait_target_cancellable` when a worker refreshes only one entry, such
as a file published with an atomic rename. Pass reusable scratch storage
and an app-owned cancellation counter. Unrelated notifications are read
and discarded; overflow and watch lifecycle events are always reported
because the caller may need to rescan or reopen. A refresh is not proof
of a file's current contents. The worker owns the reopen and lifecycle
policy, and the watch does not spawn a thread or access other directories.

A cancellation observed in the same native poll as readability wins and
drains neither descriptor in that observation. Explicitly drain the
cancellation counter to resume; prior unrelated batches may already
have been consumed. The timeout uses one monotonic budget. A zero
timeout checks at most one batch rather than trying to drain the queue.

Sources: [Bionic inotify header](https://android.googlesource.com/platform/bionic/+/c13fb75/libc/include/sys/inotify.h)
and [Linux inotify contract](https://man7.org/linux/man-pages/man7/inotify.7.html).
On API 35 the fixture publishes a new app-private inode, cancels while
the move-in is pending, and verifies that the same notice and complete
file generation remain available after resuming.

After a refresh event, `refresh_published_app_file` compares the live name
to a retained open generation by device and inode. It distinguishes the
same inode, an absent name, and a newly opened read-only generation. Only
the last case opens file contents; the previous descriptor and its offset
are untouched. The lookup anchors the actual inode using `O_PATH`,
rejects symlinks and nonregular entries, and reopens only the anchored
descriptor. An outcome is a snapshot of the name at lookup, not a promise
about later replacements or in-place writes.
See [open(2), O_PATH and O_NOFOLLOW](https://man7.org/linux/man-pages/man2/open.2.html)
and [rename(2)](https://man7.org/linux/man-pages/man2/rename.2.html).

For one to eight distinct names, use `read_targets_batch` or
`wait_targets_cancellable` to distribute a single inotify batch in caller
order. A slot with no notice is empty. Overflow and directory-wide lifecycle
notices affect every slot. Duplicates, invalid names and empty selections
fail before the watch is read. As with a single target, the wait returns the
first relevant batch, not a promise that all targets have an event. The API 35
fixture retains both rename sides after a pending cancellation, in the
requested order, with an empty slot for the unrelated target.

A consumer that reads completed file generations can use
`wait_filtered_targets_cancellable` with a per-name `DirectoryTargetFilter`.
For example select `CLOSED_AFTER_WRITE | MOVED_TO` to ignore creation and
metadata churn in the returned batch and refresh on close or atomic publication. Include
`MOVED_FROM | REMOVED` if disappearing entries also invalidate your cache.
These are hints, not proof of durability or the current inode. Watched
directory lifecycle and overflow still require a rescan regardless of mask.

For busy directories, `NativeDirectoryWatch::with_entry_interests` asks
the kernel not to queue unselected child event kinds at all. For example,
`CLOSED_AFTER_WRITE | MOVED_TO` observes completed in-place writes and
atomic replacements without queueing ordinary create or attribute events.
The default constructor still subscribes to all supported child kinds.
Every per-name filter must overlap the subscription. Unrelated names with
a subscribed kind can still wake the worker; an inode move or queue overflow
still requires revalidation. No real-device throughput or energy result is
implied by filtering the queue.

The watched directory's own attribute changes are also reported as a
directory-wide invalidation. Linux supplies no child name for those
records; later named records in the same batch remain available. A
chmod of the directory does not, by itself, mean the watch was retired.
See [inotify event name and watch semantics](https://man7.org/linux/man-pages/man7/inotify.7.html).
