# Job queue

Date verified: 2026-11-07 (sqlite.org documentation; behaviour checked by the storage tests with the bundled SQLite 3.54.1)

## Finding

- `octet_length(X)` returns the number of bytes of a text value and reads only its stored length (https://sqlite.org/lang_corefunc.html#octet_length). It is a built-in function and runs in a `CHECK` constraint with `trusted_schema` off.
- A recursive common table expression that joins with `UNION` adds a row only once, so a walk over a graph with cycles ends; `UNION ALL` would loop (https://sqlite.org/lang_with.html).
- `UPDATE` takes a `WITH RECURSIVE` prefix and a `RETURNING` clause (https://sqlite.org/lang_update.html, https://sqlite.org/lang_returning.html).
- A partial index may be `UNIQUE`; the constraint then holds only for rows that match its `WHERE` clause (https://sqlite.org/partialindex.html).
- `PRAGMA quick_check` verifies `CHECK` and `NOT NULL` constraints like `integrity_check`; it skips only `UNIQUE` constraints and index content (https://sqlite.org/pragma.html#pragma_quick_check).
- Foreign key actions run as trigger programs, bounded by `SQLITE_LIMIT_TRIGGER_DEPTH` (1000 by default) whatever `recursive_triggers` says (https://sqlite.org/foreignkeys.html, https://sqlite.org/limits.html); a cascade through a deeper tree fails.

## Decision

- The application starts no jobs yet; the queue is a library for track sources and other long work ([track sources](local-library-and-track-sources.md)).
- Background work is stored in the `jobs` table of the library database, so it shares its transactions, its backups and its schema check. No new dependency.
- States: `queued`, `running`, `paused`, `failed`, `done`, `cancelled`. The first three are active.
- A job has a kind, an opaque payload of at most 64 KiB, an optional idempotency key and an optional parent; trees are at most 8 levels deep, far below the depth at which SQLite stops nested cascades. Kinds and error codes are short lowercase names. While a job with a given key and parent is active, enqueueing the same key under the same parent returns that job; a finished job releases the key (a partial unique index). Keys of different parents do not meet, so cancelling one import never takes work from another.
- The schema checks every value the library reads back (identifier format position by position, kind and code names, byte lengths, counters and times within range), so `quick_check` on open refuses a database with a job the library could not read. `length` and `GLOB` stop at a NUL character, so names are also checked by `octet_length`. Free text (payload, key) is read with invalid UTF-8 replaced. The lease counts claims modulo 2^53 and attempts never pass the maximum, so a claim never overflows a column.
- Claiming takes the job of the runner's kinds that has been due longest, sets it running and raises its attempts and its lease. Each kind is looked up on its own on an index in claim order (`kind, next_run_at_ms, created_at_ms, id` over queued jobs), so neither many due jobs nor jobs of other kinds slow a claim down. A job whose key is held by a run the runner has not finished yet waits, so a cancelled run and its replacement never work on the same thing at once; the runner passes the keys of its runs, as a pruned job is gone from the table. This holds across parents on purpose: the same key names the same source in every import. When nothing is due, queued and paused jobs changed later than the clock now reads move back by as much, and pausing or resuming keeps that shift, so a clock that went back does not add its step to their waits. A clock that goes back and then forward again (a slow clock corrected after start) shortens those waits by the step instead; the wall clock is the only time that survives a restart, and a wait cut short only means an early retry. A result is recorded only for the lease the job was claimed with and only while it is running, so a run that outlived a cancellation or a pause never overwrites a later run.
- A failed run is tried again after the delay the task asks for (at most 30 days), otherwise after a random delay up to 5 s doubled per attempt, at most 10 minutes. A job that has used its attempts (5 by default, at most 100) fails with the code of the last run.
- Cancelling and pausing apply to the job and all its active descendants; resuming and trying again apply to the tree as well. A run cut short by a pause does not count as an attempt. A child is added only to an active parent and starts paused under a paused one, so a cancelled import gains no new work. Resuming does nothing below a paused or cancelled job: a job runs again with its parent. Trying again skips everything below a cancelled job, brings jobs below a paused one back paused, and of failed jobs that share a parent and a key brings back only the newest.
- On opening the library, jobs left running by an ended process go back to the queue 2 s apart; their interrupted run stays counted, so a job that keeps ending the process fails as `interrupted` once its attempts are used.
- Finished trees older than a given age are removed with their descendants unless one of them is active or changed within that age. A chain deeper than the cascade bound can only be planted in the database from outside; removing it fails, and with it the pruning call.
- The runner (`crates/jobs`) runs a fixed number of worker threads, as the work is mostly blocking (external processes, hashing, SQLite); one runner serves a library. A worker claims under the runner's lock, so a cancellation always finds the run it has to stop, and never claims a job whose previous run has not returned yet. Idle workers sleep until new work is added or the next job is due, at most one minute. A panicking task fails its job with `panicked`. A result the database refuses (a full disk, a lock held elsewhere) is written again with growing pauses up to 30 s; the job stays running meanwhile. On shutdown running tasks are told to stop and their jobs go back to the queue uncounted, unless they finished first.

## Sources

- https://sqlite.org/lang_corefunc.html#octet_length
- https://sqlite.org/lang_with.html
- https://sqlite.org/lang_update.html
- https://sqlite.org/lang_returning.html
- https://sqlite.org/partialindex.html
- https://sqlite.org/pragma.html#pragma_quick_check
- https://sqlite.org/foreignkeys.html
- https://sqlite.org/limits.html
