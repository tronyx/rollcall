-- Indexes for foreign keys that had none, so deleting what they point at
-- (an account, a model, a printer, a filament, a spool, a location, a model
-- file) finds the rows to clear or delete without reading the whole table.
-- MySQL makes these by itself.
CREATE INDEX activity_actor_idx ON activity (actor_id);
CREATE INDEX print_queue_model_idx ON print_queue (model_id);
CREATE INDEX print_queue_printer_idx ON print_queue (printer_id);
CREATE INDEX project_filaments_filament_idx ON project_filaments (filament_id);
CREATE INDEX mqtt_inputs_spool_idx ON mqtt_inputs (spool_id);
CREATE INDEX mqtt_inputs_location_idx ON mqtt_inputs (location_id);
CREATE INDEX model_file_links_file_idx ON model_file_links (file_id);
