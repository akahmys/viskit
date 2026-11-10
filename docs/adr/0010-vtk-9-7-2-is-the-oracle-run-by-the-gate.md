# ADR-0010: VTK 9.7.2 is the oracle, run by the gate on the owner's machine

- **Status**: Amended
- **Date**: 2026-11-07

## Context

TESTING.md T13 held every writer to VTK's Python reading its output back, through a
script to come with the first writer, `scripts/audit/vtk_oracle.py` (ADR-0001). The first
writer, `.vtu` from `viskit-io`, was planned on 2026-11-07.

TESTING.md §3 installed VTK's Python by `python3 -m venv`. On the owner's machine
`python3` was 3.9.6, and PyPI's `vtk` 9.7.2, its newest release (uploaded 2026-11-04),
offered wheels for Python 3.10 and later only, so the install found no distribution.
`uv venv --python 3.13` with `uv pip install vtk==9.7.2` installed it, VTK reporting
9.7.2 on Python 3.13.16.

AUDITING.md had said that the gate's tests include the Oracle-tier tests where VTK's
Python is installed, while TESTING.md §1 marked those tests `#[ignore]`, which a plain
`cargo test` skips: as written, no gate would have run them.

The owner chose, when asked on 2026-11-07: the oracle's form below, VTK 9.7.2, `uv` in
TESTING.md §3, and that the gate requires the oracle on the owner's machine and skips it
on GitHub Actions.

## Decision

- `scripts/audit/vtk_oracle.py` names the VTK version it is run with, 9.7.2, and refuses
  any other. Given a file, it reads it with VTK and prints what VTK read, one line each: the
  dataset's kind and counts, and every array, its name, its element type, its components
  and its values as the hexadecimal of their little-endian bytes, so that a test compares
  them by bits (PLANNING.md §6, 7). Its output needs no parser beyond splitting lines.
- An Oracle-tier test is named `oracle_*` and marked `#[ignore = "needs VTK's Python"]`.
  It writes a file under the test's temporary directory, runs the script on it with
  `out/vtk-venv/bin/python`, and compares the lines with those its dataset gives.
- The gate runs them, after the tests, by `cargo test --workspace --all-features --
  --ignored oracle_`. On the owner's machine a missing `out/vtk-venv`, or a VTK other than
  the script's, fails the gate; on GitHub Actions the step is skipped, the run on the
  owner's machine before a push being the one a change lands on.
- TESTING.md §3 installs VTK's Python with `uv`, at the version the script names.

## Consequences

- A writer cannot land on the owner's machine without VTK reading its output back.
- GitHub Actions does not check the formats; the owner's run before a push does.
- Raising the VTK version is a change to the script, and so to a rule, recorded here.

## Amendment (2026-11-07)

With the `.vtp` and `.vti` writers, the owner chose, when asked on 2026-11-07, that
`vtk_oracle.py` also prints, for polygonal data, the connectivity and offsets of its
vertices, lines, polygons and strips, and, for an image, its extent, origin, spacing and
direction, the last three as the hexadecimal of their `Float64` bytes, so that a
decimal number written in the XML is held to the bits it was written from.

## Amendment (2026-11-07)

With the `.vtm` writer, the owner chose, when asked on 2026-11-07, that `vtk_oracle.py`
also prints a multiblock's tree, each block's place and name, and every dataset in it as
it prints one alone. `.pvd` was measured to have no reader or writer in VTK 9.7.2's
Python, so VTK cannot be its oracle; the owner chose to hold `.pvd` until a use asks for
it, rather than take ParaView's `pvpython` as a second oracle or write it with none.

## Amendment (2026-11-07)

A `.vtm` left without its closing `</vtkMultiBlockDataSet>`, which is not well-formed XML,
was read by VTK 9.7.2 to an empty multiblock, VTK logging the parse error while the
script exited 0, so an oracle test expecting an empty tree passed on a file VTK had
refused. VTK's warning that it dropped an active array of the wrong components had
likewise been printed and passed. The owner chose, when asked on 2026-11-07, that any
error or warning VTK gives while the script reads and describes a file fails the run:
the script catches them with a `vtkStringOutputWindow`, measured to catch both, and to
catch nothing on a file VTK reads cleanly.

## Amendment (2026-11-07)

The retrospective of stage 0 found the oracle's first grids passing with every point on
one line, their cells collapsed, until the owner opened them in ParaView (TESTING.md T8).
Measured with VTK 9.7.2's `vtkCellSizeFilter` on 2026-11-07: a collinear triangle and a
bow-tie quadrilateral were sized 0, and a tetrahedron, hexahedron, wedge and pyramid
turned inside out were given a negative volume, while a voxel or a pixel was sized by its
bounds, a voxel in a hexahedron's order still 1. The owner chose, when asked on
2026-11-07, that `vtk_oracle.py` prints a `degenerate` line for each cell of one to three
dimensions whose size is not positive, which no test expects, so that such test data
fails before it is looked at; a voxel or pixel out of order is left to the eye.

## Amendment (2026-11-07)

With the readers (ADR-0013), TESTING.md T13 asked for golden files written by VTK, each
kept with the script and the VTK version that wrote it. CODING.md L4 allows a script only
under `scripts/audit/`, `scripts/hooks/` or `xtask`, so none can lie beside the files.
A file of 50 points VTK 9.7.2 wrote in binary was about 2.6 KB, measured on 2026-11-07.
The owner chose, when asked on 2026-11-07:

- `scripts/audit/vtk_golden.py`, run with VTK's Python at the version `vtk_oracle.py`
  names, writes every golden file into `crates/viskit-io/tests/data/`, which the
  repository holds: for each kind, `ascii`, and `binary`, `appended` raw and `appended`
  base64, each with `UInt32` and `UInt64` headers, uncompressed, by zlib and by LZ4, and
  besides `BigEndian` and cells of `Int32` connectivity and offsets.
- Beside each file it writes, as `<file>.oracle`, what `vtk_oracle.py` prints of it,
  after a first line naming the script and the VTK version. A test of `viskit-io`, not
  ignored, reads each golden file with viskit and compares what it read with those lines,
  by bits, so that GitHub Actions and the mutants run it too (TESTING.md T11).
- An oracle test runs `vtk_oracle.py` on each golden file again and compares its output
  with the `.oracle` file, so that an expectation VTK no longer gives fails the gate on
  the owner's machine.

With `read_vtm`, which the owner approved on 2026-11-08, the script also wrote two
multiblocks, `tree-default.vtm` and `tree-ascii.vtm`, each with its datasets in the
directory VTK names after it, by VTK's default settings and in ascii, and their `.oracle`
files, so that a `.vtm` VTK wrote is read as VTK reads it.

## Amendment (2026-11-08)

The retrospective of stage 1 found `grid-int32-cells.vtu` and `poly-int32-cells.vtp` first
written with `Int64` cells, the writer's `SetIdTypeToInt32` not reaching them, and the
golden tests passing on them: VTK 9.7.2 reads `Int32` cells as `Int64`, so their `.oracle`
files say `Int64` either way, measured on 2026-11-08, and nothing held a file to what its
name says. The owner chose, when asked on 2026-11-08, that `vtk_golden.py` reads back what
each file it writes declares, its byte order, header, compressor, arrays' format, appended
encoding and cells' type, a `.vtm`'s through each of its datasets, and fails unless they
are what the file's name says. Writing the cells as `Int64`, the big-endian files
little-endian, and the appended raw files base64 each made it fail.

## Amendment (2026-11-10)

The gate on GitHub Actions had skipped the Oracle-tier tests, so the formats were held
only by the owner's run before a push, an unresolved problem ROADMAP.md §1 carried from
stage 0. Measured on 2026-11-10 in a headless Linux container: `uv pip install
vtk==9.7.2` installed VTK 9.7.2 into a `uv venv --python 3.13`, `vtk_oracle.py --check`
reported it, and the 16 Oracle-tier tests passed in 47 s, after `import vtk` found
`libGL`, `libXrender` and `libX11`. The owner chose, when asked on 2026-11-10, that the
gate runs them on GitHub Actions too:

- `audit.yml` installs those three libraries by `apt-get`, `uv` 0.11.32 from its release
  archive, checked against the SHA-256 its release states, and VTK's Python into
  `out/vtk-venv` at the version `vtk_oracle.py` names, as TESTING.md §3 does.
- The gate no longer skips the step on GitHub Actions: a missing `out/vtk-venv`, or a VTK
  other than the script's, fails it there as on the owner's machine.

The run on the owner's machine before a push is still the one a change lands on; GitHub
Actions now checks the formats after it.
