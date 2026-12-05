-- Electricity is often billed to five decimal places, e.g. 0.10263 per kWh.
ALTER TABLE user_settings ALTER COLUMN electricity_rate TYPE NUMERIC(12,6);
