-- 3MF projects saved without slicing now show the filaments they're set to
-- print with, so read again the ones that showed nothing.

UPDATE model_files SET print_info = NULL WHERE print_info = '[]';
