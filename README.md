<img src="apps/dashboard/public/favicon.svg" width="72" alt="LOC MAIL logo">

# LOC MAIL

**Capture the email your applications send, without delivering it.**

LOC MAIL is a local SMTP testing platform. Point your application at it and every
message is captured on your own machine, where you can inspect the HTML, text,
headers, raw source and attachments. It never delivers or relays anything, and
it works entirely offline.

## Features

### Capture

- A local SMTP server that never delivers or relays anything.
- One port for every project: the username and password decide where a message
  goes.
- Messages up to 25 MB by default, configurable up to 100 MB.

### Projects

- A separate inbox and SMTP credentials for each project.
- Credentials you can view at any time, with ready-to-copy settings for `.env`,
  Laravel, Node.js, Django, Rails and curl.
- Rotate credentials, or switch SMTP off for a project.

### Inspect email

- HTML preview at phone, tablet or full width.
- Plain text with clickable links, all headers and the raw source.
- Every recipient, including Bcc.
- Download attachments, or the whole message as `.eml`.

### Find and manage

- New email appears instantly, without reloading.
- Search subjects, addresses and message text.
- Filter by project, sender, recipient, date, attachments or unread.
- Sort by date, subject, sender or size.
- Mark messages read or unread, and delete one or many.

### Storage

- A dashboard with totals, a 14-day activity chart and recent emails.
- Storage use overall and for each project.
- Automatic cleanup after 7 days by default. Choose 1, 3, 7, 14 or 30 days, or
  never, for everything or per project.
- Remove attachments while keeping the messages, or delete the messages too.

### Notifications

- Browser or native notifications, with optional sound.
- Choose whether they show the sender, subject and a preview.

### Ways to run it

- In your browser, as a desktop app, or both, sharing one mailbox.
- As a background service on macOS, Linux and Windows.
- A desktop tray icon, with options to start at sign-in and to start hidden.
- The `locmail` command to start, stop and check the engine.
- An HTTP API and live event stream for scripts and tools.
- Light and dark mode.

### Privacy and security

- Works offline, and your mail stays on your computer.
- SMTP listens only on this computer unless you allow otherwise. The dashboard
  always does, and refuses requests from other websites.
- Email HTML is sandboxed: scripts never run, and remote images load only when
  you ask.
- SMTP passwords are encrypted on disk.
- No sign-up or sign-in. Read the [warning below](#quick-start-from-source) before
  using it on a shared computer.

## Install

macOS and Linux:

```sh
curl -fsSL https://github.com/enioladev1/LOCMAIL/releases/latest/download/install.sh | sh
```

Windows (PowerShell):

```powershell
irm https://github.com/enioladev1/LOCMAIL/releases/latest/download/install.ps1 | iex
```

For the desktop app, download the file for your computer from the
[releases page](https://github.com/enioladev1/LOCMAIL/releases/latest):

| Computer               | File ending in      |
| ---------------------- | ------------------- |
| Mac with Apple silicon | `Apple-Silicon.dmg` |
| Mac with Intel         | `Intel.dmg`         |
| Windows                | `Windows-setup.exe` |
| Linux                  | `Linux.AppImage`    |

## Quick start (from source)

Requirements: [Rust](https://rustup.rs) (the version in `rust-toolchain.toml` is
selected automatically), Node.js 22.12 or newer, and
[pnpm](https://pnpm.io/installation).

```sh
# 1. Build the dashboard, which is compiled into the engine.
pnpm --dir apps/dashboard install
pnpm --dir apps/dashboard build

# 2. Build and run the engine.
cargo run --release -p locmail-engine --bin locmail -- serve

# 3. In another terminal, open the dashboard (http://localhost:8025).
cargo run --release -p locmail-engine --bin locmail -- open
```

There is no sign-up or sign-in. Create a project in the dashboard, then copy its
SMTP settings into your application. They stay visible on the project's **SMTP
setup** tab:

```dotenv
MAIL_HOST=127.0.0.1
MAIL_PORT=1025
MAIL_USERNAME=lm_xxxxxxxxxxxxxxxxxxxx
MAIL_PASSWORD=xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx
MAIL_ENCRYPTION=null
```

> [!IMPORTANT]
> Without a sign-in, any program or user account on your computer can open the
> dashboard and read captured mail and SMTP passwords. Do not run LOC MAIL on a
> machine shared with people you do not trust, and never put the dashboard behind
> a proxy or port forward.

## The `locmail` command

| Command                     | Purpose                                    |
| --------------------------- | ------------------------------------------ |
| `locmail serve`             | Run the engine in the foreground           |
| `locmail open`              | Open the dashboard in your browser         |
| `locmail status`            | Show whether the engine is running         |
| `locmail stop`              | Stop it gracefully                         |
| `locmail service install`   | Run it in the background from sign-in      |
| `locmail service uninstall` | Remove the service (captured mail is kept) |

## Desktop application

```sh
pnpm --dir apps/dashboard install
pnpm --dir apps/desktop install
pnpm --dir apps/desktop dev      # development
pnpm --dir apps/desktop build    # installable bundle
```

The app starts the bundled engine, or connects to one that is already running
(and never stops an engine it did not start).

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md).

## Licence

Licensed under either of [Apache License 2.0](LICENSE-APACHE) or
[MIT licence](LICENSE-MIT), at your option. Contributions are accepted under the
same terms.
