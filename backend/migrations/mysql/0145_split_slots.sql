-- A filament split between the spool that ran out partway and the one that
-- finished the print. The part from the second spool is a slot of its own,
-- and says which slot it was split from; everything the split did besides is
-- kept on that part, to undo it exactly:
-- the weight event that emptied the spool that ran out, the spool the whole
-- filament had been taken from (null when it was waiting for one), and
-- whether each of the two spools was still sealed.
ALTER TABLE print_slots ADD COLUMN split_from SMALLINT CHECK (split_from >= 1);
ALTER TABLE print_slots ADD COLUMN emptied_event_id BIGINT;
ALTER TABLE print_slots ADD COLUMN split_spool_id BINARY(16);
ALTER TABLE print_slots ADD COLUMN ran_out_was_sealed BOOLEAN NOT NULL DEFAULT false;
ALTER TABLE print_slots ADD COLUMN finished_was_sealed BOOLEAN NOT NULL DEFAULT false;
ALTER TABLE print_slots ADD CONSTRAINT print_slots_emptied_event_fk
    FOREIGN KEY (emptied_event_id) REFERENCES spool_weight_events (id) ON DELETE SET NULL;
ALTER TABLE print_slots ADD CONSTRAINT print_slots_split_spool_fk
    FOREIGN KEY (split_spool_id) REFERENCES spools (id) ON DELETE SET NULL;
-- A slot is split once; its new part can be split again.
CREATE UNIQUE INDEX print_slots_split_uq ON print_slots (print_id, split_from);
