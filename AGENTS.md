If you’re working on experiments or research, read [experiments/README.md](experiments/README.md).

For research tooling, `python3 -B loop.py --source PATH --with-observations` is an optional way to check [recorded intent and related questions](docs/design/observability.md#starting-from-a-source) before choosing a design. Verify the sources and look beyond the recorded links.

[Automatic CI](.github/ci.py) checks the project on every change. Native changes run on Linux. Sensitive paths, Windows hints and native changes on main or the merge queue also run on Windows. Add `ci:windows` if the selector might miss a Windows risk.

Hosted Mac checks are opt-in. Prefer a local check for Mac behavior when available. Add `ci:macos` to the PR when you need a hosted Mac, for example to check Keychain, packaging or a Mac-specific build. Use `ci:full` or a manual CI run to request all three platforms. A PR label applies to that PR only.
