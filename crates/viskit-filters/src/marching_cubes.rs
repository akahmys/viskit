//! Clean-room 3D cell cutting/contouring triangulation tables (ADR-0030, ADR-0031).
//!
//! Derived in `const fn` from VTK's linear cell topologies, Montani–Scateni–Scopigno (1994)
//! implicit face disambiguation (separating `>=` corners on ambiguous faces), and strictly
//! interior-diagonal ear clipping of the resulting face-edge cycles with `-∇` winding.

/// Corner pairs of the 12 cube (`Voxel`) edges, ordered X, Y, then Z (`c0 < c1`).
pub(crate) const EDGES: [[u8; 2]; 12] = [
    [0, 1],
    [2, 3],
    [4, 5],
    [6, 7],
    [0, 2],
    [1, 3],
    [4, 6],
    [5, 7],
    [0, 4],
    [1, 5],
    [2, 6],
    [3, 7],
];

const CUBE_FACES: &[&[u8]] =
    &[&[0, 4, 6, 2], &[1, 3, 7, 5], &[0, 1, 5, 4], &[2, 6, 7, 3], &[0, 2, 3, 1], &[4, 5, 7, 6]];

/// Permutation mapping each `Voxel` corner index `0..8` to its `Hexahedron` corner index.
pub(crate) const VOXEL_TO_HEX: [usize; 8] = [0, 1, 3, 2, 4, 5, 7, 6];

/// Corner pairs of the 6 `Tetra` edges.
pub(crate) const TETRA_EDGES: [[u8; 2]; 6] = [[0, 1], [0, 2], [0, 3], [1, 2], [1, 3], [2, 3]];

const TETRA_FACES: &[&[u8]] = &[&[0, 2, 1], &[0, 1, 3], &[1, 2, 3], &[2, 0, 3]];

/// Corner pairs of the 8 `Pyramid` edges.
pub(crate) const PYRAMID_EDGES: [[u8; 2]; 8] =
    [[0, 1], [0, 3], [0, 4], [1, 2], [1, 4], [2, 3], [2, 4], [3, 4]];

const PYRAMID_FACES: &[&[u8]] = &[&[0, 3, 2, 1], &[0, 1, 4], &[1, 2, 4], &[2, 3, 4], &[3, 0, 4]];

/// Corner pairs of the 9 `Wedge` edges.
pub(crate) const WEDGE_EDGES: [[u8; 2]; 9] =
    [[0, 1], [0, 2], [0, 3], [1, 2], [1, 4], [2, 5], [3, 4], [3, 5], [4, 5]];

const WEDGE_FACES: &[&[u8]] =
    &[&[0, 2, 1], &[3, 4, 5], &[0, 1, 4, 3], &[1, 2, 5, 4], &[2, 0, 3, 5]];

const NO_EDGE: u8 = u8::MAX;

/// Triangles emitted for a single 3D cell corner sign mask (`0..=5` triangles of cell edge
/// indices).
#[derive(Debug, Clone, Copy)]
pub(crate) struct CellTris {
    pub(crate) count: u8,
    pub(crate) tris: [[u8; 3]; 5],
}

/// All 256 `Voxel` / `Hexahedron` cases, built at compile time from cube topology.
pub(crate) const TABLE: [CellTris; 256] = build_cell_table(&EDGES, CUBE_FACES);

/// All 16 `Tetra` cases, built at compile time from tetrahedron topology.
pub(crate) const TETRA_TABLE: [CellTris; 16] = build_cell_table(&TETRA_EDGES, TETRA_FACES);

/// All 32 `Pyramid` cases, built at compile time from pyramid topology.
pub(crate) const PYRAMID_TABLE: [CellTris; 32] = build_cell_table(&PYRAMID_EDGES, PYRAMID_FACES);

/// All 64 `Wedge` cases, built at compile time from wedge topology.
pub(crate) const WEDGE_TABLE: [CellTris; 64] = build_cell_table(&WEDGE_EDGES, WEDGE_FACES);

const fn edge_id(edges: &[[u8; 2]], a: u8, b: u8) -> u8 {
    let mut e = 0_usize;
    loop {
        let [u, v] = edges[e];
        if (u == a && v == b) || (u == b && v == a) {
            #[expect(clippy::cast_possible_truncation, reason = "cell edge count <= 12")]
            return e as u8;
        }
        e += 1;
    }
}

const fn build_edge_faces(edges: &[[u8; 2]], faces: &[&[u8]]) -> [u8; 12] {
    let mut masks = [0_u8; 12];
    let mut fi = 0_usize;
    while fi < faces.len() {
        let face = faces[fi];
        let mut m = 0_usize;
        while m < face.len() {
            let e = edge_id(edges, face[m], face[(m + 1) % face.len()]);
            masks[e as usize] |= 1_u8 << fi;
            m += 1;
        }
        fi += 1;
    }
    masks
}

const fn build_next(mask: u8, edges: &[[u8; 2]], faces: &[&[u8]]) -> [u8; 12] {
    let mut nxt = [NO_EDGE; 12];
    let mut fi = 0_usize;
    while fi < faces.len() {
        let face = faces[fi];
        let flen = face.len();
        let (mut entries, mut last_entry, mut last_exit) = (0_u8, NO_EDGE, NO_EDGE);
        let mut m = 0_usize;
        while m < flen {
            let b0 = (mask >> face[m]) & 1 != 0;
            let b1 = (mask >> face[(m + 1) % flen]) & 1 != 0;
            if !b0 && b1 {
                entries += 1;
                last_entry = edge_id(edges, face[m], face[(m + 1) % flen]);
            } else if b0 && !b1 {
                last_exit = edge_id(edges, face[m], face[(m + 1) % flen]);
            }
            m += 1;
        }
        if entries == 1 {
            nxt[last_entry as usize] = last_exit;
        } else {
            let mut m2 = 0_usize;
            while m2 < flen {
                let b0 = (mask >> face[m2]) & 1 != 0;
                let b1 = (mask >> face[(m2 + 1) % flen]) & 1 != 0;
                if !b0 && b1 {
                    let e_in = edge_id(edges, face[m2], face[(m2 + 1) % flen]);
                    let e_out = edge_id(edges, face[(m2 + 1) % flen], face[(m2 + 2) % flen]);
                    nxt[e_in as usize] = e_out;
                }
                m2 += 1;
            }
        }
        fi += 1;
    }
    nxt
}

const fn trace_cycle(nxt: &[u8; 12], start: u8, visited: &mut u16) -> ([u8; 12], usize) {
    let mut cyc = [0_u8; 12];
    let mut len = 0_usize;
    let mut cur = start;
    while (*visited & (1_u16 << cur)) == 0 {
        cyc[len] = cur;
        len += 1;
        *visited |= 1_u16 << cur;
        cur = nxt[cur as usize];
    }
    (cyc, len)
}

const fn ear_clip(cyc: &mut [u8; 12], mut len: usize, edge_faces: &[u8; 12], out: &mut CellTris) {
    while len != 3 {
        let mut idx = 0_usize;
        loop {
            let prev = (idx + len - 1) % len;
            let next = (idx + 1) % len;
            let (a, b, c) = (cyc[prev], cyc[idx], cyc[next]);
            if (edge_faces[a as usize] & edge_faces[c as usize]) == 0 {
                out.tris[out.count as usize] = [a, b, c];
                out.count += 1;
                len -= 1;
                let mut k = idx;
                while k != len {
                    cyc[k] = cyc[k + 1];
                    k += 1;
                }
                break;
            }
            idx += 1;
        }
    }
    out.tris[out.count as usize] = [cyc[0], cyc[1], cyc[2]];
    out.count += 1;
}

const fn build_cell(
    mask: u8,
    edges: &[[u8; 2]],
    faces: &[&[u8]],
    edge_faces: &[u8; 12],
) -> CellTris {
    let mut out = CellTris { count: 0, tris: [[0; 3]; 5] };
    let nxt = build_next(mask, edges, faces);
    let mut visited = 0_u16;
    let mut start = 0_usize;
    while start < edges.len() {
        if nxt[start] != NO_EDGE && (visited & (1_u16 << start)) == 0 {
            #[expect(clippy::cast_possible_truncation, reason = "start < edges.len() <= 12")]
            let (mut cyc, len) = trace_cycle(&nxt, start as u8, &mut visited);
            ear_clip(&mut cyc, len, edge_faces, &mut out);
        }
        start += 1;
    }
    out
}

const fn build_cell_table<const N: usize>(edges: &[[u8; 2]], faces: &[&[u8]]) -> [CellTris; N] {
    let edge_faces = build_edge_faces(edges, faces);
    let mut table = [CellTris { count: 0, tris: [[0; 3]; 5] }; N];
    let mut mask = 0_usize;
    while mask < N {
        #[expect(clippy::cast_possible_truncation, reason = "mask index < N <= 256")]
        {
            table[mask] = build_cell(mask as u8, edges, faces, &edge_faces);
        }
        mask += 1;
    }
    table
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    fn find_edge(edges: &[[u8; 2]], a: u8, b: u8) -> u8 {
        let pos = edges.iter().position(|&[u, v]| (u == a && v == b) || (u == b && v == a));
        u8::try_from(pos.expect("cell edge")).expect("edge < 12")
    }

    fn expected_face_edges(edges: &[[u8; 2]], faces: &[&[u8]], mask: u8) -> BTreeSet<(u8, u8)> {
        let mut out = BTreeSet::new();
        for &face in faces {
            let n = face.len();
            let bits: Vec<bool> = face.iter().map(|&c| (mask >> c) & 1 != 0).collect();
            let entries: Vec<usize> = (0..n).filter(|&m| !bits[m] && bits[(m + 1) % n]).collect();
            let exits: Vec<usize> = (0..n).filter(|&m| bits[m] && !bits[(m + 1) % n]).collect();
            if entries.len() == 1 {
                let (e0, e1) = (entries[0], exits[0]);
                out.insert((
                    find_edge(edges, face[e0], face[(e0 + 1) % n]),
                    find_edge(edges, face[e1], face[(e1 + 1) % n]),
                ));
            } else if entries.len() == 2 {
                for m0 in entries {
                    let m1 = (m0 + 1) % n;
                    out.insert((
                        find_edge(edges, face[m0], face[m1]),
                        find_edge(edges, face[m1], face[(m1 + 1) % n]),
                    ));
                }
            }
        }
        out
    }

    fn edge_face_masks(edges: &[[u8; 2]], faces: &[&[u8]]) -> Vec<u8> {
        let mut out = vec![0_u8; edges.len()];
        for (fi, &face) in faces.iter().enumerate() {
            for m in 0..face.len() {
                let e = usize::from(find_edge(edges, face[m], face[(m + 1) % face.len()]));
                out[e] |= 1_u8 << fi;
            }
        }
        out
    }

    fn edge_mid(edges: &[[u8; 2]], pts: &[[f64; 3]], edge: u8) -> [f64; 3] {
        let [c0, c1] = edges[usize::from(edge)];
        let (p0, p1) = (pts[usize::from(c0)], pts[usize::from(c1)]);
        [0.5 * (p0[0] + p1[0]), 0.5 * (p0[1] + p1[1]), 0.5 * (p0[2] + p1[2])]
    }

    fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
        [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
    }

    fn verify_cell_table(
        table: &[CellTris],
        edges: &[[u8; 2]],
        faces: &[&[u8]],
        pts: &[[f64; 3]],
        max_tris: u8,
    ) {
        let ef = edge_face_masks(edges, faces);
        for (mask, cell) in table.iter().enumerate() {
            assert!(cell.count <= max_tris, "mask {mask} has {} tris", cell.count);
            let mut dir_edges = BTreeSet::new();
            for tri in &cell.tris[..usize::from(cell.count)] {
                assert!(tri.iter().all(|&e| usize::from(e) < edges.len()));
                assert!(tri[0] != tri[1] && tri[1] != tri[2] && tri[2] != tri[0]);
                assert_eq!(
                    ef[usize::from(tri[0])] & ef[usize::from(tri[1])] & ef[usize::from(tri[2])],
                    0
                );
                let [p0, p1, p2] = tri.map(|e| edge_mid(edges, pts, e));
                let n = cross(
                    [p1[0] - p0[0], p1[1] - p0[1], p1[2] - p0[2]],
                    [p2[0] - p0[0], p2[1] - p0[1], p2[2] - p0[2]],
                );
                assert!(n[0] * n[0] + n[1] * n[1] + n[2] * n[2] > 1e-12);
                for (u, v) in [(tri[0], tri[1]), (tri[1], tri[2]), (tri[2], tri[0])] {
                    if !dir_edges.remove(&(v, u)) {
                        dir_edges.insert((u, v));
                    }
                }
            }
            assert_eq!(
                dir_edges,
                expected_face_edges(edges, faces, u8::try_from(mask).expect("m"))
            );
        }
    }

    #[test]
    fn all_3d_cell_tables_produce_valid_non_coplanar_tris_and_closed_boundaries() {
        let cube_pts: Vec<[f64; 3]> = (0..8)
            .map(|c| [f64::from(c & 1), f64::from((c >> 1) & 1), f64::from((c >> 2) & 1)])
            .collect();
        let tet_pts = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
        let pyr_pts =
            [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 1.0, 0.0], [0.0, 1.0, 0.0], [0.5, 0.5, 1.0]];
        let wed_pts = [
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 1.0],
            [1.0, 0.0, 1.0],
            [0.0, 1.0, 1.0],
        ];
        verify_cell_table(&TABLE, &EDGES, CUBE_FACES, &cube_pts, 5);
        verify_cell_table(&TETRA_TABLE, &TETRA_EDGES, TETRA_FACES, &tet_pts, 2);
        verify_cell_table(&PYRAMID_TABLE, &PYRAMID_EDGES, PYRAMID_FACES, &pyr_pts, 4);
        verify_cell_table(&WEDGE_TABLE, &WEDGE_EDGES, WEDGE_FACES, &wed_pts, 4);
    }

    #[test]
    fn single_corner_and_ambiguous_masks_wind_and_separate_positively() {
        let cube_pts: Vec<[f64; 3]> = (0..8)
            .map(|c| [f64::from(c & 1), f64::from((c >> 1) & 1), f64::from((c >> 2) & 1)])
            .collect();
        let normal_of = |tri: [u8; 3]| {
            let [p0, p1, p2] = tri.map(|e| edge_mid(&EDGES, &cube_pts, e));
            cross(
                [p1[0] - p0[0], p1[1] - p0[1], p1[2] - p0[2]],
                [p2[0] - p0[0], p2[1] - p0[1], p2[2] - p0[2]],
            )
        };
        assert_eq!(
            (TABLE[0x01].count, TABLE[0xFE].count, TABLE[0x09].count, TABLE[0xF6].count),
            (1, 1, 2, 4)
        );
        assert!(normal_of(TABLE[0x01].tris[0]).iter().all(|&x| x > 0.0));
        assert!(normal_of(TABLE[0xFE].tris[0]).iter().all(|&x| x < 0.0));
        let t_tet = &TETRA_TABLE[0x01].tris[0];
        let tet_pts = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
        let [q0, q1, q2] = t_tet.map(|e| edge_mid(&TETRA_EDGES, &tet_pts, e));
        let n_tet = cross(
            [q1[0] - q0[0], q1[1] - q0[1], q1[2] - q0[2]],
            [q2[0] - q0[0], q2[1] - q0[1], q2[2] - q0[2]],
        );
        assert!(n_tet.iter().all(|&x| x > 0.0));
    }
}
