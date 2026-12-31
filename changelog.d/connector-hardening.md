### Security

- **Rollcall Connectors**: the example Compose file runs the Rollcall Connector with no Linux capabilities, no way to gain privileges and a read-only file system, apart from its volume.
- **Images**: only the `main` and `develop` branches can publish images and downloads under those names; a tag with the same name no longer can.
