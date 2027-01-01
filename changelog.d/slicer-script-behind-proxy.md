### Fixed

- **Slicer script**: Cloudflare, in front of Rollcall, refused what the script sent (403, "error code: 1010"). The script also took the page of a sign-in in front of Rollcall, such as Authelia or Organizr, for Rollcall, and said the slice was waiting when it wasn't. It now says that something else answered, and doesn't follow it. Download the script again from the Prints page.
- **Prints page**: the steps for the slicer script say to add `--connector` for the Rollcall Connector for Windows.
