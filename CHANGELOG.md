# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.8.1] - 2026-12-23

### Fixed

- Upgraded `httpmock` dev-dependency from `0.7` to `0.9` to remove unmaintained transitive dependencies `async-std` (`RUSTSEC-2025-0052`) and `pin-utils` (`RUSTSEC-2026-0441`), clearing all `cargo audit` warnings.
- Updated integration tests for `httpmock` `0.9` APIs (`is_true`, `calls`, `assert_calls`, `body_includes`, and `req.body().as_ref()`).

[0.8.1]: https://github.com/Fohlen/llmutils/compare/v0.8.0...v0.8.1
