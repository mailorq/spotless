# Contributing

Thank you for looking at Spotless. Bug reports, fixes, tests and improvements of the documentation are welcome.

## Before you start

- Search the [issues](https://github.com/mailorq/spotless/issues) first.
- For anything larger than a small fix, open an issue and agree on the approach before writing code.
- A security problem is not a public issue: see [SECURITY.md](SECURITY.md).

## What fits

Spotless plays a local library of the user's own files. It stays small, offline and private, so these are not accepted:

- downloading or streaming music, reading the lists of streaming services, or parsers for them;
- circumventing digital rights management, access control or bot checks;
- looking up metadata or covers on the network, telemetry, accounts, a server or synchronisation;
- anything that sends data about the user anywhere.

Sources of audio other than folders are written outside this repository, against the [track source](docs/extending.md) interface.

## Set up

Follow [docs/development.md](docs/development.md). The design notes in [docs/README.md](docs/README.md) explain why the parts work as they do.

## Changes

1. Fork the repository and make a branch from `dev`, named `feature/<topic>` or `fix/<topic>`.
2. Keep one change per commit. Write the message in English, in the past tense, starting in lower case: `fixed the queue after removing the playing track`. A larger change gets a body that says why.
3. Add a test for every fix and for every new rule. It must fail without your change. Audio and pictures used by tests are generated; do not add recordings or copyrighted files.
4. Run the checks listed in [docs/development.md](docs/development.md#checks).
5. Open a pull request into `dev`. The `main` branch holds releases only.

## Rules of the code

- Rust is the default. Another language needs a reason written in the pull request.
- A new dependency has a license compatible with GPL-3.0, passes `cargo deny check` and is pinned in the lock files. Say in the pull request why it is needed.
- A decision about a format, a library or a platform is checked against its primary source and written down in `docs/decisions`.
- Every text of the interface goes through `src/i18n`. The interface stays usable with the keyboard alone, and in both themes.
- Source files start with `SPDX-License-Identifier: GPL-3.0-or-later`.

## License of contributions

By opening a pull request you agree that your work is licensed under GPL-3.0-or-later, and that you have the right to contribute it.
