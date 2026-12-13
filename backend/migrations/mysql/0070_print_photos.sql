-- Photos of a print: how it came out. A photo now belongs to a spool, a
-- filament, a piece of equipment or a print. As for the others, the app
-- makes sure exactly one is set.

ALTER TABLE photos
    ADD COLUMN print_id BINARY(16) AFTER equipment_id,
    ADD KEY photos_print_idx (print_id),
    ADD CONSTRAINT photos_print_fk FOREIGN KEY (print_id) REFERENCES prints (id) ON DELETE CASCADE;
