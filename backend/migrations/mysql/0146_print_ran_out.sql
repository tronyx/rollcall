-- A spool that a Bambu Lab printer's reports show running out partway
-- through a print: nothing is taken until that is confirmed.
-- On the print's waiting filament: the percent it was at, the percent the
-- spool put in then ran out at too, and the spool that ran out, when known.
-- `spool_id` is the spool that finished the print, when known.
ALTER TABLE print_slots ADD COLUMN ran_out_at SMALLINT CHECK (ran_out_at BETWEEN 1 AND 99);
ALTER TABLE print_slots ADD COLUMN ran_out_again_at SMALLINT CHECK (ran_out_again_at BETWEEN 1 AND 99);
ALTER TABLE print_slots ADD COLUMN ran_out_spool_id BINARY(16);
ALTER TABLE print_slots ADD CONSTRAINT print_slots_ran_out_spool_fk
    FOREIGN KEY (ran_out_spool_id) REFERENCES spools (id) ON DELETE SET NULL;
-- Where the print a printer is on paused or changed trays, and the spool in
-- each slot then (JSON). Kept like `job_trays`, for a restart of Rollcall.
ALTER TABLE printer_connections ADD COLUMN job_stops TEXT;
