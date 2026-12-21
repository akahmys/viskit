# ADR-0050: No work is done for nothing

- **Status**: Accepted
- **Date**: 2026-12-09

## Context

On 2026-12-09, at `650e258`, clippy 0.1.98's `pedantic` and `nursery` groups were run over
the workspace's libraries once, to measure, and gave 481 warnings. Most are style:
`missing_const_for_fn` (107), `redundant_pub_crate` (110), or change what is computed,
`suboptimal_flops` (173), whose `mul_add` rounds once where the code rounds twice. Five
lints found work done for nothing, and over every target, at `4e988c3`, they hit 18 places:

| Lint | Hits | What is wasted |
| :--- | :--- | :--- |
| `or_fun_call` | 11 | an error built, a `String` allocated, or a dataset cloned, on the path that does not use it (`ok_or`, `map_or`, `unwrap_or`) |
| `unnecessary_wraps` | 2 | a `Result` that is never `Err`, which every caller handles |
| `needless_pass_by_value` | 2 | an owned argument the function only reads |
| `significant_drop_in_scrutinee` | 2 | a `Mutex` guard held to the end of a `match` that needs only the value taken out of it |
| `unused_self` | 1 | a method taking `self` it never reads |

Three of the hits are in tests: a test returning `Result` it never fails with, a test helper
taking an owned argument, and an `unwrap_or` building its default eagerly.

The owner approved the rule on 2026-12-09, as the refactoring's third unit.

## Decision

CODING.md gains Rule 22: no work is done for nothing, held by the five lints, denied in
`[workspace.lints.clippy]` and so run by the gate's clippy over every target and feature
set. Rule 19's list of lints an `#[expect]` may cover is unchanged, so the rule has no
exception: each of the 18 hits is fixed in the commit that adds the lints. The three in
tests change a signature or an argument, no assertion.

The other lints of the two groups are not adopted: style is held by `cargo fmt` and review,
and `suboptimal_flops` changes results, which is not refactoring (PLANNING.md §7).

## Consequences

A value built for a path not taken, a `Result` that cannot fail, an owned argument only
read, a guard held past its use, and an unused `self` fail the gate. These lints are in
`nursery` or `pedantic`, where clippy may change a lint between releases; a lint that
starts to fire on a toolchain update is met when the pin moves (Rule 10).
