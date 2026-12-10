# Security

## What creator-portal keeps

| What | Where |
|---|---|
| Settings: paths to the plan, ledgers and watcher files, the port, the platform list | `~/.config/creator-portal/config.json` |
| The snapshot store: posts, hourly counts, follower counts, each run's outcome, links made by hand, holds, accepted tool binaries, and every reply attempt with its text | `portal.db` in the data directory (owner-only) |
| Backups of the store | `backups/` in the data directory (owner-only) |
| The scheduled job's log | `logs/` in the data directory |

The data directory is `~/Library/Application Support/creator-portal` on
macOS. The portal keeps no platform credential. Each platform's tool keeps
its own sign-in, in its own keychain item or vault.

## The local web server

- `serve` listens on 127.0.0.1 only.
- Every request must name that listener in `Host`.
- Every API request must carry a secret that is made at each launch and
  appears only in the page the server serves.
- A change must also be a JSON `POST` from the page's own origin.
- Replies and links need `serve --writes`.
- The page's Content-Security-Policy allows scripts and styles from the
  portal only, and forbids framing.
- Text from the platforms is rendered as text.

The secret protects against other web pages in the same browser, not
against other programs running as you. Anything running under your
account can read the page and the store, as it can any file of yours.

## Replies

A reply is sent only after a preview, which runs the platform tool's own
dry run, and a confirmation of exactly that reply. The tool's `--force`
is passed for that one action and nothing else.

## Reporting

Report a vulnerability privately through GitHub's "Report a
vulnerability" on this repository.
