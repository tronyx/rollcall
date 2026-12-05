-- Sliced 3MFs from Bambu Studio now give the slicer's time estimate for
-- each plate, for what printing a model costs in power, so read them again.

UPDATE model_files SET print_info = NULL WHERE print_info IS NOT NULL;
