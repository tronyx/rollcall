-- 3MFs now say which plates they have a picture of, for the model page, so
-- read them again.

UPDATE model_files SET print_info = NULL WHERE print_info IS NOT NULL;
