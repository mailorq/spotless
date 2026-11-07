-- SPDX-License-Identifier: GPL-3.0-or-later
-- Background work that survives a restart. A claim sets a job to `running` and raises
-- `lease`; a result is recorded only for the lease the job was claimed with. Children of a
-- job are cancelled, paused and resumed with it.
CREATE TABLE jobs (
    id TEXT PRIMARY KEY NOT NULL,
    parent_id TEXT REFERENCES jobs (id) ON DELETE CASCADE,
    kind TEXT NOT NULL CHECK (length(kind) BETWEEN 1 AND 64),
    payload TEXT NOT NULL CHECK (octet_length(payload) <= 65536),
    idempotency_key TEXT CHECK (length(idempotency_key) BETWEEN 1 AND 512),
    state TEXT NOT NULL
        CHECK (state IN ('queued', 'running', 'paused', 'failed', 'done', 'cancelled')),
    attempts INTEGER NOT NULL CHECK (attempts >= 0),
    max_attempts INTEGER NOT NULL CHECK (max_attempts BETWEEN 1 AND 100),
    lease INTEGER NOT NULL CHECK (lease >= 0),
    next_run_at_ms INTEGER NOT NULL,
    error_code TEXT CHECK (length(error_code) BETWEEN 1 AND 64),
    created_at_ms INTEGER NOT NULL,
    updated_at_ms INTEGER NOT NULL
) STRICT;

CREATE INDEX jobs_due ON jobs (next_run_at_ms) WHERE state = 'queued';
CREATE INDEX jobs_parent ON jobs (parent_id, created_at_ms);
CREATE INDEX jobs_roots ON jobs (created_at_ms) WHERE parent_id IS NULL;
-- An idempotency key is held within one parent, and only while its job is active; a
-- finished job releases it.
CREATE UNIQUE INDEX jobs_active_key ON jobs (ifnull(parent_id, ''), idempotency_key)
    WHERE state IN ('queued', 'running', 'paused');
