-- What a print cost in power: how long it ran, what its printer draws, and
-- what electricity costs.
ALTER TABLE prints ADD COLUMN duration_s INTEGER CHECK (duration_s IS NULL OR duration_s >= 0);
ALTER TABLE printers ADD COLUMN power_w INTEGER CHECK (power_w IS NULL OR power_w > 0);
ALTER TABLE user_settings ADD COLUMN electricity_rate NUMERIC
    CHECK (electricity_rate IS NULL OR electricity_rate >= 0);
-- When the job a connected printer is on started, for how long it ran.
ALTER TABLE printer_connections ADD COLUMN job_started_at TEXT;

-- The filament a project is planned to need.
CREATE TABLE project_filaments (
    id          BLOB PRIMARY KEY,
    project_id  BLOB NOT NULL REFERENCES projects (id) ON DELETE CASCADE,
    filament_id BLOB NOT NULL REFERENCES filaments (id) ON DELETE CASCADE,
    grams       NUMERIC NOT NULL CHECK (grams > 0),
    created_at  TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%f+00:00', 'now')),
    UNIQUE (project_id, filament_id)
);
