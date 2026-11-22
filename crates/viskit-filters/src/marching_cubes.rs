//! Clean-room Marching Cubes triangulation table (ADR-0030).
//!
//! Derived in `const fn` from Lorensen–Cline (1987) cube topology, Montani–Scateni–Scopigno
//! (1994) implicit face disambiguation (separating `>= iso` corners on ambiguous faces), and
//! strictly interior-diagonal ear clipping of the resulting face-edge cycles with `-∇f`
//! triangle winding.

/// Corner pairs of the 12 cube edges, ordered 4 along X, 4 along Y, then 4 along Z, with
/// lower corner index first (`c0 < c1`).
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

/// Cube faces as 4-corner loops ordered counter-clockwise when viewed from outside the cube.
pub(crate) const FACES: [[u8; 4]; 6] =
    [[0, 4, 6, 2], [1, 3, 7, 5], [0, 1, 5, 4], [2, 6, 7, 3], [0, 2, 3, 1], [4, 5, 7, 6]];

const NO_EDGE: u8 = u8::MAX;

/// Triangles emitted for a single Marching Cubes 8-corner sign mask (`0..=5` triangles of
/// cube edge indices `0..12`).
#[derive(Debug, Clone, Copy)]
pub(crate) struct CellTris {
    pub(crate) count: u8,
    pub(crate) tris: [[u8; 3]; 5],
}

/// All 256 Marching Cubes cases, built at compile time from cube topology.
pub(crate) const TABLE: [CellTris; 256] = build_table();

const fn edge_id(a: u8, b: u8) -> u8 {
    let mut e = 0_usize;
    loop {
        let [u, v] = EDGES[e];
        if (u == a && v == b) || (u == b && v == a) {
            #[expect(clippy::cast_possible_truncation, reason = "edge index e < 12")]
            return e as u8;
        }
        e += 1;
    }
}

const fn build_edge_faces() -> [u8; 12] {
    let mut masks = [0_u8; 12];
    let mut fi = 0_usize;
    while fi < 6 {
        let face = FACES[fi];
        let mut m = 0_usize;
        while m < 4 {
            let e = edge_id(face[m], face[(m + 1) % 4]);
            masks[e as usize] |= 1_u8 << fi;
            m += 1;
        }
        fi += 1;
    }
    masks
}

const fn build_next(mask: u8) -> [u8; 12] {
    let mut nxt = [NO_EDGE; 12];
    let mut fi = 0_usize;
    while fi < 6 {
        let face = FACES[fi];
        let mut entries = 0_u8;
        let mut last_entry = NO_EDGE;
        let mut last_exit = NO_EDGE;
        let mut m = 0_usize;
        while m < 4 {
            let b0 = (mask >> face[m]) & 1 != 0;
            let b1 = (mask >> face[(m + 1) % 4]) & 1 != 0;
            if !b0 && b1 {
                entries += 1;
                last_entry = edge_id(face[m], face[(m + 1) % 4]);
            } else if b0 && !b1 {
                last_exit = edge_id(face[m], face[(m + 1) % 4]);
            }
            m += 1;
        }
        if entries == 1 {
            nxt[last_entry as usize] = last_exit;
        } else {
            let mut m2 = 0_usize;
            while m2 < 4 {
                let b0 = (mask >> face[m2]) & 1 != 0;
                let b1 = (mask >> face[(m2 + 1) % 4]) & 1 != 0;
                if !b0 && b1 {
                    let e_in = edge_id(face[m2], face[(m2 + 1) % 4]);
                    let e_out = edge_id(face[(m2 + 1) % 4], face[(m2 + 2) % 4]);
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

const fn build_cell(mask: u8, edge_faces: &[u8; 12]) -> CellTris {
    let mut out = CellTris { count: 0, tris: [[0; 3]; 5] };
    let nxt = build_next(mask);
    let mut visited = 0_u16;
    let mut start = 0_u8;
    while start < 12 {
        if nxt[start as usize] != NO_EDGE && (visited & (1_u16 << start)) == 0 {
            let (mut cyc, len) = trace_cycle(&nxt, start, &mut visited);
            ear_clip(&mut cyc, len, edge_faces, &mut out);
        }
        start += 1;
    }
    out
}

const fn build_table() -> [CellTris; 256] {
    let edge_faces = build_edge_faces();
    let mut table = [CellTris { count: 0, tris: [[0; 3]; 5] }; 256];
    let mut mask = 0_usize;
    while mask < 256 {
        #[expect(clippy::cast_possible_truncation, reason = "mask index < 256")]
        {
            table[mask] = build_cell(mask as u8, &edge_faces);
        }
        mask += 1;
    }
    table
}

#[cfg(test)]
mod tests {
    use super::*;

    fn midpoint(edge: u8) -> [f64; 3] {
        let [c0, c1] = EDGES[usize::from(edge)];
        let corner = |c: u8| [f64::from(c & 1), f64::from((c >> 1) & 1), f64::from((c >> 2) & 1)];
        let (p0, p1) = (corner(c0), corner(c1));
        [0.5 * (p0[0] + p1[0]), 0.5 * (p0[1] + p1[1]), 0.5 * (p0[2] + p1[2])]
    }

    fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
        [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
    }

    fn find_edge(a: u8, b: u8) -> u8 {
        let pos = EDGES.iter().position(|&[u, v]| (u == a && v == b) || (u == b && v == a));
        u8::try_from(pos.expect("cube edge")).expect("edge < 12")
    }

    fn expected_face_edges(mask: u8) -> std::collections::BTreeSet<(u8, u8)> {
        let mut out = std::collections::BTreeSet::new();
        for face in FACES {
            let bits = face.map(|c| (mask >> c) & 1 != 0);
            let entries: Vec<usize> = (0..4).filter(|&m| !bits[m] && bits[(m + 1) % 4]).collect();
            let exits: Vec<usize> = (0..4).filter(|&m| bits[m] && !bits[(m + 1) % 4]).collect();
            if entries.len() == 1 {
                let (e0, e1) = (entries[0], exits[0]);
                out.insert((
                    find_edge(face[e0], face[(e0 + 1) % 4]),
                    find_edge(face[e1], face[(e1 + 1) % 4]),
                ));
            } else if entries.len() == 2 {
                for m0 in entries {
                    let m1 = (m0 + 1) % 4;
                    out.insert((
                        find_edge(face[m0], face[m1]),
                        find_edge(face[m1], face[(m1 + 1) % 4]),
                    ));
                }
            }
        }
        out
    }

    #[test]
    fn all_256_cases_produce_valid_non_degenerate_triangles_and_closed_face_boundaries() {
        for (mask, cell) in TABLE.iter().enumerate() {
            assert!(cell.count <= 5, "mask {mask} has {} tris", cell.count);
            let mut dir_edges = std::collections::BTreeSet::new();
            for tri in &cell.tris[..usize::from(cell.count)] {
                assert!(tri.iter().all(|&e| e < 12));
                assert!(tri[0] != tri[1] && tri[1] != tri[2] && tri[2] != tri[0]);
                let [p0, p1, p2] = tri.map(midpoint);
                let n = cross(
                    [p1[0] - p0[0], p1[1] - p0[1], p1[2] - p0[2]],
                    [p2[0] - p0[0], p2[1] - p0[1], p2[2] - p0[2]],
                );
                let area2 = n[0] * n[0] + n[1] * n[1] + n[2] * n[2];
                assert!(area2 > 1e-12, "zero area triangle in mask {mask}");
                for a in 0..3 {
                    let mid = (p0[a] + p1[a] + p2[a]) / 3.0;
                    assert!(mid > 0.0 && mid < 1.0, "coplanar face triangle in mask {mask}");
                }
                for (u, v) in [(tri[0], tri[1]), (tri[1], tri[2]), (tri[2], tri[0])] {
                    if !dir_edges.remove(&(v, u)) {
                        dir_edges.insert((u, v));
                    }
                }
            }
            let expected_edges = expected_face_edges(u8::try_from(mask).expect("u8"));
            assert_eq!(dir_edges, expected_edges, "face boundary mismatch on mask {mask}");
        }
    }

    #[test]
    fn single_corner_and_ambiguous_masks_wind_and_separate_positively() {
        let normal_of = |tri: [u8; 3]| {
            let [p0, p1, p2] = tri.map(midpoint);
            cross(
                [p1[0] - p0[0], p1[1] - p0[1], p1[2] - p0[2]],
                [p2[0] - p0[0], p2[1] - p0[1], p2[2] - p0[2]],
            )
        };
        assert_eq!(TABLE[0x01].count, 1);
        assert_eq!(TABLE[0xFE].count, 1);
        assert_eq!(TABLE[0x09].count, 2);
        assert_eq!(TABLE[0xF6].count, 4);
        let n_pos = normal_of(TABLE[0x01].tris[0]);
        let n_neg = normal_of(TABLE[0xFE].tris[0]);
        assert!(n_pos.iter().all(|&x| x > 0.0), "mask 0x01 normal {n_pos:?}");
        assert!(n_neg.iter().all(|&x| x < 0.0), "mask 0xFE normal {n_neg:?}");
    }
}
