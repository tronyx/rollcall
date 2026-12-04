-- What a print cost in power: how long it ran, what its printer draws, and
-- what electricity costs.
ALTER TABLE prints ADD COLUMN duration_s INTEGER CHECK (duration_s IS NULL OR duration_s >= 0);
ALTER TABLE printers ADD COLUMN power_w INTEGER CHECK (power_w IS NULL OR power_w > 0);
ALTER TABLE user_settings ADD COLUMN electricity_rate DECIMAL(10,4)
    CHECK (electricity_rate IS NULL OR electricity_rate >= 0);
-- When the job a connected printer is on started, for how long it ran.
ALTER TABLE printer_connections ADD COLUMN job_started_at DATETIME(6);

-- The filament a project is planned to need.
CREATE TABLE project_filaments (
    id          BINARY(16) PRIMARY KEY,
    project_id  BINARY(16) NOT NULL,
    filament_id BINARY(16) NOT NULL,
    grams       DECIMAL(8,2) NOT NULL CHECK (grams > 0),
    created_at  DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    UNIQUE KEY project_filaments_uq (project_id, filament_id),
    CONSTRAINT project_filaments_project_fk FOREIGN KEY (project_id) REFERENCES projects (id) ON DELETE CASCADE,
    CONSTRAINT project_filaments_filament_fk FOREIGN KEY (filament_id) REFERENCES filaments (id) ON DELETE CASCADE
) DEFAULT CHARSET = utf8mb4;
