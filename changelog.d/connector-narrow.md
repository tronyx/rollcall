### Security

- **Rollcall Connectors**: a Rollcall Connector no longer connects to a cloud server's metadata address (169.254.169.254, fd00:ec2::254). For a Bambu Lab printer's files it opens at most two connections at a time beside each port-990 connection, and only within 30 seconds of that connection opening or of the last file connection ending, so holding port 990 open no longer opens every port on the printer.
