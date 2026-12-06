-- A printer with more than one tool (IDEX, a tool changer) has a nozzle per
-- tool. Tool 0 stays `printers.nozzle_diameter_mm`; the tools after it are
-- listed here.
CREATE TABLE printer_nozzles (
    printer_id   BINARY(16) NOT NULL,
    tool         SMALLINT NOT NULL CHECK (tool BETWEEN 1 AND 15),
    diameter_mm  DECIMAL(3,2) NOT NULL CHECK (diameter_mm > 0),
    PRIMARY KEY (printer_id, tool),
    CONSTRAINT printer_nozzles_printer_fk FOREIGN KEY (printer_id) REFERENCES printers (id) ON DELETE CASCADE
) DEFAULT CHARSET = utf8mb4;
