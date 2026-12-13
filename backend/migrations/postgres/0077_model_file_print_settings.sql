-- What each 3MF was set up to print on, read from the slicer's project
-- settings, for the Models page's filters. print_settings_read: the file has
-- been read (each value can still be NULL when it doesn't say).
ALTER TABLE model_files ADD COLUMN print_printer VARCHAR(100);
ALTER TABLE model_files ADD COLUMN print_nozzle_mm VARCHAR(10);
ALTER TABLE model_files ADD COLUMN print_layer_mm VARCHAR(10);
ALTER TABLE model_files ADD COLUMN print_bed_type VARCHAR(100);
ALTER TABLE model_files ADD COLUMN print_settings_read BOOLEAN NOT NULL DEFAULT false;
