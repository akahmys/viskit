# ADR-0054: Upgrade `viskit-brodo` to `brodo` 3.0 and release viskit 2.0.0

- **Status**: Accepted
- **Date**: 2026-12-22

## Context

`viskit-brodo` depended on `brodo = "1.2"` (resolved to `1.4.0` in `Cargo.lock`, ADR-0016),
while `brodo` on crates.io had reached `3.0.0` (with typed `LeafNumber` arguments on
`GridView::leaf` and format version 3 cache/archive files). Because `viskit-brodo`'s public
API (`to_multiblock`, `to_sparse`, `Blocks`) exposes `brodo::view::GridView` and
`brodo::error::FormatError`, upgrading `brodo` from `1.x` to `3.x` is a semver MAJOR break
(`TESTING.md` V2, V9).

In addition, `viskit_filters::Error` is not `#[non_exhaustive]` (ADR-0009), so Stage 10–13
filters (`Calculator`, `CleanPolyData::tolerance`, `Smooth::new`) had reused
`Error::NonFiniteBound` to avoid a `1.x` semver break, violating `CODING.md` Rule 21's
clarity intent.

## Decision

1. Raise the workspace `brodo` dependency from `1.2` to `3.0` (`brodo 3.0.0`, superseding
   ADR-0016) and adapt `viskit-brodo` (`GridView::leaf(LeafNumber::new(n))`) and tests to
   `brodo` 3.0.
2. Add three dedicated variants to `viskit_filters::Error`:
   - `Error::InvalidExpression(String)` for `Calculator` syntax and literal errors,
   - `Error::InvalidTolerance(f64)` for `CleanPolyData::tolerance`,
   - `Error::InvalidRelaxation(f64)` for `Smooth::new`.
3. Release **`2.0.0`** across the seven crates and `python/`, declaring `### Breaking` in
   `CHANGELOG.md` (TESTING.md V2, V9).

## Consequences

- `viskit-brodo` interoperates directly with `brodo` 3.0.0 (`GridView` layout version 2).
- `Calculator`, `CleanPolyData` and `Smooth` return descriptive, dedicated `Error`
  variants instead of `Error::NonFiniteBound`.
- Downstream callers upgrading from `1.x` update their `brodo` dependency to `3.0` and any
  exhaustive `match` on `viskit_filters::Error` to handle the three new variants.
