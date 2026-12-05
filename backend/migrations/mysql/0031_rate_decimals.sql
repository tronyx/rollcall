-- Electricity is often billed to five decimal places, e.g. 0.10263 per kWh.
ALTER TABLE user_settings
    MODIFY electricity_rate DECIMAL(12,6) CHECK (electricity_rate IS NULL OR electricity_rate >= 0);
