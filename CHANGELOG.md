# Changelog

## 0.2.0

- `revoke` now takes the score to 0.0. Before, it raised trust.
- `set` now gives the score that was set, and rounding no longer puts it below its own level. `update` with low evidence now lowers trust.
- Too few reports now means "not known": `is_trusted` is false and `level_of` is `Unknown`.
- NaN strengths, scores and factors can no longer produce NaN or amplified scores.
- `propagate_from` no longer counts the same event twice.
- `set`, `update`, `revoke` and `restore` return whether anything was stored.
- New: `known_consensus`.
