# 0017 Job queue

Date verified: 2026-11-07 (sqlite.org documentation; behaviour checked against the bundled SQLite 3.53.2 by the storage tests)

## Finding

- `octet_length(X)` returns the number of bytes of a text value and reads only its stored length (https://sqlite.org/lang_corefunc.html#octet_length). It is a built-in function and runs in a `CHECK` constraint with `trusted_schema` off.
- A recursive common table expression that joins with `UNION` adds a row only once, so a walk over a graph with cycles ends; `UNION ALL` would loop (https://sqlite.org/lang_with.html).
- `UPDATE` takes a `WITH RECURSIVE` prefix and a `RETURNING` clause (https://sqlite.org/lang_update.html, https://sqlite.org/lang_returning.html).
- A partial index may be `UNIQUE`; the constraint then holds only for rows that match its `WHERE` clause (https://sqlite.org/partialindex.html).

## Decision

- Background work is stored in the `jobs` table of the library database, so it shares its transactions, its backups and its schema check. No new dependency.
- States: `queued`, `running`, `paused`, `failed`, `done`, `cancelled`. The first three are active.
- A job has a kind, an opaque payload of at most 64 KiB, an optional idempotency key and an optional parent. Kinds and error codes are short lowercase names. While a job with a given key is active, enqueueing the same key returns that job; a finished job releases the key (a partial unique index).
- Claiming takes the job of the runner's kinds that has been due longest, sets it running and raises its attempts and its lease in one statement. A result is recorded only for the lease the job was claimed with and only while it is running, so a run that outlived a cancellation or a pause never overwrites a later run.
- A failed run is tried again after the delay the task asks for (at most 30 days), otherwise after a random delay up to 5 s doubled per attempt, at most 10 minutes. A job that has used its attempts (5 by default, at most 100) fails with the code of the last run.
- Cancelling and pausing apply to the job and all its active descendants; resuming and trying again apply to the tree as well. A run cut short by a pause does not count as an attempt. A child is added only to an active parent and starts paused under a paused one, so a cancelled import gains no new work.
- On opening the library, jobs left running by an ended process go back to the queue 2 s apart; their interrupted run stays counted, so a job that keeps ending the process fails as `interrupted` once its attempts are used.
- Finished trees older than a given age are removed with their descendants unless one of them is active or changed within that age.
- The runner (`crates/jobs`) runs a fixed number of worker threads, as the work is mostly blocking (external processes, hashing, SQLite). A worker claims under the runner's lock, so a cancellation always finds the run it has to stop, and never claims a job whose previous run has not returned yet. Idle workers sleep until new work is added or the next job is due, at most one minute. A panicking task fails its job with `panicked`. On shutdown running tasks are told to stop and their jobs go back to the queue uncounted, unless they finished first.

## Sources

- https://sqlite.org/lang_corefunc.html#octet_length
- https://sqlite.org/lang_with.html
- https://sqlite.org/lang_update.html
- https://sqlite.org/lang_returning.html
- https://sqlite.org/partialindex.html
