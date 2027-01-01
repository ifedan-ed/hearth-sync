# hearth-sync-system: what the host needs of Windows and macOS

The calls of Windows that the standard library does not offer, for the
client's host (`crates/cli`) and the token's file (`crates/remote`), so
that both keep `unsafe` out:

- `pipe`: the control channel's named pipe, served with a security
  descriptor that admits the user who runs the client alone, and never a
  client on another computer.
- `private`: a folder or file made the user's alone (an access list with
  one entry, the user), and the check that one is.
- `console`: Ctrl-C, Ctrl-Break, the console closed, the user signing out
  and the computer shutting down, as one call the host hands the stop to.
- `clock`: the time since boot, sleep included, and this boot's number.

On macOS it is `clock` alone (the boot's id for its number); on Linux the
crate is empty.
