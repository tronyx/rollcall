-- Maintenance per printer: jobs that come round every so many print hours
-- or days, whichever comes first, like "Lubricate the Z rods every 200 h".
CREATE TABLE maintenance_tasks (
    id           BLOB PRIMARY KEY,
    owner_id     BLOB NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    printer_id   BLOB NOT NULL REFERENCES printers (id) ON DELETE CASCADE,
    name         TEXT NOT NULL CHECK (length(trim(name)) > 0),
    every_hours  INTEGER CHECK (every_hours IS NULL OR every_hours > 0),
    every_days   INTEGER CHECK (every_days IS NULL OR every_days > 0),
    notes        TEXT,
    created_at   TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%f+00:00', 'now')),
    CONSTRAINT maintenance_tasks_every_ck CHECK (every_hours IS NOT NULL OR every_days IS NOT NULL)
);
CREATE INDEX maintenance_tasks_printer_idx ON maintenance_tasks (printer_id);

-- What was done and when: a task, a part replaced (its wear reset), or
-- anything else in a note.
CREATE TABLE maintenance_log (
    id            BLOB PRIMARY KEY,
    owner_id      BLOB NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    printer_id    BLOB NOT NULL REFERENCES printers (id) ON DELETE CASCADE,
    task_id       BLOB REFERENCES maintenance_tasks (id) ON DELETE SET NULL,
    equipment_id  BLOB REFERENCES equipment (id) ON DELETE SET NULL,
    done_at       TEXT NOT NULL,
    note          TEXT,
    created_at    TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%f+00:00', 'now'))
);
CREATE INDEX maintenance_log_printer_idx ON maintenance_log (printer_id, done_at);
CREATE INDEX maintenance_log_task_idx ON maintenance_log (task_id);
