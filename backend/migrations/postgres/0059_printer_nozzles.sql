-- A printer with more than one tool (IDEX, a tool changer) has a nozzle per
-- tool. Tool 0 stays `printers.nozzle_diameter_mm`; the tools after it are
-- listed here.
CREATE TABLE printer_nozzles (
    printer_id   UUID NOT NULL REFERENCES printers (id) ON DELETE CASCADE,
    tool         SMALLINT NOT NULL CHECK (tool BETWEEN 1 AND 15),
    diameter_mm  NUMERIC(3,2) NOT NULL CHECK (diameter_mm > 0),
    PRIMARY KEY (printer_id, tool)
);
