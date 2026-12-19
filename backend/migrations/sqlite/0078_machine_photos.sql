-- A picture of a printer or a dryer. A photo now belongs to a spool, a
-- filament, a piece of equipment, a print, a printer or a dryer, and a
-- printer or dryer has at most one. SQLite can't change a CHECK, so the
-- table is rebuilt.

CREATE TABLE photos_new (
    id              BLOB PRIMARY KEY,
    spool_id        BLOB REFERENCES spools (id) ON DELETE CASCADE,
    filament_id     BLOB REFERENCES filaments (id) ON DELETE CASCADE,
    equipment_id    BLOB REFERENCES equipment (id) ON DELETE CASCADE,
    print_id        BLOB REFERENCES prints (id) ON DELETE CASCADE,
    printer_id      BLOB REFERENCES printers (id) ON DELETE CASCADE,
    dryer_id        BLOB REFERENCES dryers (id) ON DELETE CASCADE,
    file_name       TEXT NOT NULL UNIQUE,
    content_type    TEXT NOT NULL,
    size_bytes      INTEGER NOT NULL CHECK (size_bytes > 0),
    original_name   TEXT,
    caption         TEXT,
    created_at      TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%f+00:00', 'now')),
    CONSTRAINT photos_one_owner_ck CHECK (
        (spool_id IS NOT NULL) + (filament_id IS NOT NULL) + (equipment_id IS NOT NULL)
        + (print_id IS NOT NULL) + (printer_id IS NOT NULL) + (dryer_id IS NOT NULL) = 1)
);
INSERT INTO photos_new
    (id, spool_id, filament_id, equipment_id, print_id, file_name, content_type, size_bytes,
     original_name, caption, created_at)
SELECT id, spool_id, filament_id, equipment_id, print_id, file_name, content_type, size_bytes,
       original_name, caption, created_at
FROM photos;
DROP TABLE photos;
ALTER TABLE photos_new RENAME TO photos;
CREATE INDEX photos_spool_idx ON photos (spool_id) WHERE spool_id IS NOT NULL;
CREATE INDEX photos_filament_idx ON photos (filament_id) WHERE filament_id IS NOT NULL;
CREATE INDEX photos_equipment_idx ON photos (equipment_id) WHERE equipment_id IS NOT NULL;
CREATE INDEX photos_print_idx ON photos (print_id) WHERE print_id IS NOT NULL;
CREATE UNIQUE INDEX photos_printer_uq ON photos (printer_id) WHERE printer_id IS NOT NULL;
CREATE UNIQUE INDEX photos_dryer_uq ON photos (dryer_id) WHERE dryer_id IS NOT NULL;
