-- Maintenance per printer: jobs that come round every so many print hours
-- or days, whichever comes first, like "Lubricate the Z rods every 200 h".
CREATE TABLE maintenance_tasks (
    id           BINARY(16) PRIMARY KEY,
    owner_id     BINARY(16) NOT NULL,
    printer_id   BINARY(16) NOT NULL,
    name         VARCHAR(200) NOT NULL CHECK (length(trim(name)) > 0),
    every_hours  INT CHECK (every_hours IS NULL OR every_hours > 0),
    every_days   INT CHECK (every_days IS NULL OR every_days > 0),
    notes        TEXT,
    created_at   DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    CONSTRAINT maintenance_tasks_every_ck CHECK (every_hours IS NOT NULL OR every_days IS NOT NULL),
    KEY maintenance_tasks_printer_idx (printer_id),
    CONSTRAINT maintenance_tasks_owner_fk FOREIGN KEY (owner_id) REFERENCES users (id) ON DELETE CASCADE,
    CONSTRAINT maintenance_tasks_printer_fk FOREIGN KEY (printer_id) REFERENCES printers (id) ON DELETE CASCADE
) DEFAULT CHARSET = utf8mb4;

-- What was done and when: a task, a part replaced (its wear reset), or
-- anything else in a note.
CREATE TABLE maintenance_log (
    id            BINARY(16) PRIMARY KEY,
    owner_id      BINARY(16) NOT NULL,
    printer_id    BINARY(16) NOT NULL,
    task_id       BINARY(16),
    equipment_id  BINARY(16),
    done_at       DATETIME(6) NOT NULL,
    note          TEXT,
    created_at    DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    KEY maintenance_log_printer_idx (printer_id, done_at),
    KEY maintenance_log_task_idx (task_id),
    CONSTRAINT maintenance_log_owner_fk FOREIGN KEY (owner_id) REFERENCES users (id) ON DELETE CASCADE,
    CONSTRAINT maintenance_log_printer_fk FOREIGN KEY (printer_id) REFERENCES printers (id) ON DELETE CASCADE,
    CONSTRAINT maintenance_log_task_fk FOREIGN KEY (task_id) REFERENCES maintenance_tasks (id) ON DELETE SET NULL,
    CONSTRAINT maintenance_log_equipment_fk FOREIGN KEY (equipment_id) REFERENCES equipment (id) ON DELETE SET NULL
) DEFAULT CHARSET = utf8mb4;
