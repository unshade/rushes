# 0004: AGPL licence and pull-request workflow

Status: Accepted

## Decision
- Licence: AGPL-3.0-or-later. Anyone may use, modify and sell the software, but whoever distributes a modified version, or offers one over a network, must publish its source under the same licence.
- `main` changes only through squash-merged pull requests whose title is a conventional commit.
- Automated releases are added once the binary does something useful.

## Consequences
Dependencies must have AGPL-compatible licences (`deny.toml`). Contributors keep their copyright, so relicensing later would need their agreement.
