-- SPDX-License-Identifier: GPL-3.0-or-later
-- Background work that survives a restart. A claim sets a job to `running` and raises
-- `lease`; a result is recorded only for the lease the job was claimed with. Children of a
-- job are cancelled, paused and resumed with it. The checks cover every value the library
-- reads back, so `quick_check` refuses a database with a job it could not read. `length`
-- and `GLOB` stop at a NUL character while `octet_length` counts every byte, so a name is
-- checked by both: equal counts mean ASCII text without NUL.
CREATE TABLE jobs (
    -- A UUID in lowercase hyphenated form.
    id TEXT PRIMARY KEY NOT NULL
        CHECK (length(id) = 36 AND octet_length(id) = 36
            AND substr(id, 9, 1) = '-' AND substr(id, 14, 1) = '-'
            AND substr(id, 19, 1) = '-' AND substr(id, 24, 1) = '-'
            AND length(replace(id, '-', '')) = 32
            AND replace(id, '-', '') NOT GLOB '*[^0-9a-f]*'),
    parent_id TEXT REFERENCES jobs (id) ON DELETE CASCADE
        CHECK (length(parent_id) = 36 AND octet_length(parent_id) = 36
            AND substr(parent_id, 9, 1) = '-' AND substr(parent_id, 14, 1) = '-'
            AND substr(parent_id, 19, 1) = '-' AND substr(parent_id, 24, 1) = '-'
            AND length(replace(parent_id, '-', '')) = 32
            AND replace(parent_id, '-', '') NOT GLOB '*[^0-9a-f]*'),
    kind TEXT NOT NULL
        CHECK (length(kind) BETWEEN 1 AND 64 AND octet_length(kind) = length(kind)
            AND kind NOT GLOB '*[^a-z0-9_.:-]*'),
    payload TEXT NOT NULL CHECK (octet_length(payload) <= 65536),
    idempotency_key TEXT CHECK (octet_length(idempotency_key) BETWEEN 1 AND 512),
    state TEXT NOT NULL
        CHECK (state IN ('queued', 'running', 'paused', 'failed', 'done', 'cancelled')),
    attempts INTEGER NOT NULL CHECK (attempts BETWEEN 0 AND max_attempts),
    max_attempts INTEGER NOT NULL CHECK (max_attempts BETWEEN 1 AND 100),
    -- Counts claims modulo 2^53, so raising it never overflows.
    lease INTEGER NOT NULL CHECK (lease BETWEEN 0 AND 9007199254740991),
    next_run_at_ms INTEGER NOT NULL CHECK (next_run_at_ms BETWEEN 0 AND 9007199254740991),
    error_code TEXT
        CHECK (length(error_code) BETWEEN 1 AND 64
            AND octet_length(error_code) = length(error_code)
            AND error_code NOT GLOB '*[^a-z0-9_.:-]*'),
    created_at_ms INTEGER NOT NULL CHECK (created_at_ms BETWEEN 0 AND 9007199254740991),
    updated_at_ms INTEGER NOT NULL CHECK (updated_at_ms BETWEEN 0 AND 9007199254740991)
) STRICT;

-- Claims look up each kind in the order jobs come due, without sorting.
CREATE INDEX jobs_due ON jobs (kind, next_run_at_ms, created_at_ms, id) WHERE state = 'queued';
-- Finds waiting jobs changed later than the clock now reads, after it went back.
CREATE INDEX jobs_waiting_changed ON jobs (updated_at_ms) WHERE state IN ('queued', 'paused');
CREATE INDEX jobs_parent ON jobs (parent_id, created_at_ms);
CREATE INDEX jobs_roots ON jobs (created_at_ms) WHERE parent_id IS NULL;
-- An idempotency key is held within one parent, and only while its job is active; a
-- finished job releases it.
CREATE UNIQUE INDEX jobs_active_key ON jobs (ifnull(parent_id, ''), idempotency_key)
    WHERE state IN ('queued', 'running', 'paused');
