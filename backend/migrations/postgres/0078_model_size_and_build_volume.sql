-- How big each model file is (the width and depth, longer side first, and
-- height of its largest part, in mm), read once from the file; size_read
-- marks it read. And each printer's build volume, for which printers a
-- model fits on.
ALTER TABLE model_files ADD COLUMN size_x_mm NUMERIC(8,1);
ALTER TABLE model_files ADD COLUMN size_y_mm NUMERIC(8,1);
ALTER TABLE model_files ADD COLUMN size_z_mm NUMERIC(8,1);
ALTER TABLE model_files ADD COLUMN size_read BOOLEAN NOT NULL DEFAULT false;
ALTER TABLE printers ADD COLUMN build_x_mm INTEGER;
ALTER TABLE printers ADD COLUMN build_y_mm INTEGER;
ALTER TABLE printers ADD COLUMN build_z_mm INTEGER;
