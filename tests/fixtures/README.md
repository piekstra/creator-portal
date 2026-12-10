# Fixtures

Invented documents in the shapes the portal reads: `pixoo community`'s own
`pixoo-community-*` documents (read until pixoo ships `social/v1`), a plan
calendar in the shape pixoo-studio's plan tool writes, and a publish ledger.
Every name, id, title and time is a dummy (`Commenter A`, ids `9000NN` and
`1000000NN`, `group1/M00/00/00/dummyN`); none was captured from an account.

`fake-social/` is a stand-in `social/v1` command-line tool for the inbox
tests: `cli.sh` answers `info`, `comments list` and `comments reply` from
the JSON beside it, and keeps its state (whether our reply is in the
thread, how a send ends, every call) in that directory.
