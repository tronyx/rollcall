### Security

- **Hosted Rollcall**: with `ROLLCALL_HOSTED=true`, which a hosting service sets, Rollcall connects only to internet addresses, for every account, admins included. Local network addresses can't be turned on, not even by a restore. Email, the Home Assistant broker, the backup storage, the model server for the AI step, notification channels and the link parser refuse local addresses, and names that lead to them. Rollcall doesn't look for printers or connect to them itself; saved connections stay. With the setting off, these work as before. See [a hosted Rollcall](docs/configuration.md#-a-hosted-rollcall).
- **Signing in**: the sign-in page says when the browser didn't keep the sign-in, and checks more strictly that the page it goes back to afterwards is one of Rollcall's own.
