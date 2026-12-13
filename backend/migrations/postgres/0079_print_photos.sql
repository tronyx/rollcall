-- Photos of a print: how it came out. A photo now belongs to a spool, a
-- filament, a piece of equipment or a print.

ALTER TABLE photos ADD COLUMN print_id UUID REFERENCES prints (id) ON DELETE CASCADE;
ALTER TABLE photos DROP CONSTRAINT photos_one_owner_ck;
ALTER TABLE photos ADD CONSTRAINT photos_one_owner_ck
    CHECK (num_nonnulls(spool_id, filament_id, equipment_id, print_id) = 1);
CREATE INDEX photos_print_idx ON photos (print_id) WHERE print_id IS NOT NULL;
