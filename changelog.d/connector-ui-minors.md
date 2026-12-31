### Changed

- **Rollcall Connectors**: when a Rollcall Connector is removed, Rollcall remembers which of its printers were connected. The form that asks how to reach such a printer opens with **Connected** ticked only if it was on before, so a printer you had turned off yourself stays off. The form also says why it asks for the access code, password or API key again when you move a printer between a Rollcall Connector and **Directly**. The API shows what is remembered as `enabled_before_removal` on a printer's connection.
