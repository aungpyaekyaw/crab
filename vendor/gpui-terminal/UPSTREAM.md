# Upstream source

Source: https://github.com/pilgrimagesoftware/gpui-terminal
Revision: `10bc559a27ba256b763503c39939e706ffd0eb18` (0.4.0).
License: MIT; see `LICENSE`.

This copy includes the upstream library, tests, manifest, and README. The only
local change is updating both GPUI Kit pins from 0.12.0 to 0.13.0 to share the
editor's GPUI types. Replace this path dependency with an upstream release when
one supports GPUI Kit 0.13.0. Keep terminal protocol and PTY logic upstream.
