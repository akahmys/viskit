# Architecture decision records

Why a rule or the design is the way it is. The design itself is in
[ARCHITECTURE.md](../../ARCHITECTURE.md); what needs a record is PLANNING.md §2.

## Writing one

- **One topic per record.** Before adding a record, check whether an existing one on the
  topic can be amended: add a dated `## Amendment` section and set its Status to
  `Amended`. A new record is for a new topic, or for reversing an old one.
- **Past tense** for the context and the amendments; a decision may be stated in the
  present. What the design is now belongs in ARCHITECTURE.md, not in a record.
- A record is not deleted. A reversed one is marked `Superseded by ADR-NNNN`; one reversed
  or narrowed in part is amended to name the record that did it.

```
# ADR-NNNN: <the decision, as a statement>

- **Status**: Proposed | Accepted | Amended | Superseded by ADR-NNNN
- **Date**: YYYY-MM-DD

## Context
## Decision
## Consequences
```

A record is `Proposed` until the human accepts it.

## Index

| # | Decision |
| :--- | :--- |
| [0001](0001-the-rules-and-the-harness-are-adopted-from-brodo.md) | The rules and the harness are adopted from brodo, with the changes viskit needs |
| [0002](0002-vtk-is-read-and-recorded-and-the-forbidden-list-is-shared.md) | VTK and ParaView may be read and are recorded; the list of forbidden sources is shared with brodo |
