# Contributing to LOC MAIL

Thank you for helping.

## Getting started

Follow [Quick start](README.md#quick-start-from-source) to build and run the app.
Use a separate data folder, so that development never touches your real mail:

```sh
export LOCMAIL_DATA_DIR="$PWD/.dev-data"
```

For anything larger than a small fix, open an issue first so the approach can be
agreed before you invest time.

## Standards

**Security**

- Treat everything from the network and from email as hostile. Bound every
  buffer, list and wait.
- Bind SQL parameters; never build queries from input.
- Never log credentials or message content.
- There is no sign-in, so a new endpoint must stay behind the host, origin and
  client-header checks, and a new desktop permission is justified.

**Code**

- Identifiers are UUIDs.
- No `unsafe`. No `unwrap`, `expect` or `panic!` outside tests unless the reason
  they cannot fail is documented.
- Errors are handled or propagated, never silently dropped.
- Interfaces use shadcn/ui components as documented, with Hugeicons.
- Comments explain why, not what.

**Dependencies**

- Add one only when it clearly earns its place, and say why in the pull request.
- Licences must be permitted by `deny.toml`.
- Versions are locked; commit the lock file changes.

**Tests**

- Bug fixes include a test that fails without the fix.
- Prefer tests through public behaviour: real SMTP connections, real HTTP.

## Pull requests

Keep each one focused, explain what changed and how you verified it, and complete
the checklist in the template.

## Licence

By contributing you agree that your work is licensed under both the Apache
License 2.0 and the MIT licence, matching the project.
