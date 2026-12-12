//! Oblique-plane slicing of `ImageData` and nested `MultiBlock`s (ADR-0047).

use viskit_core::{Attribute, DataArray, DataObject, ImageData, MultiBlock, SparseVolume};

use crate::camera::{cross, dot, unit};
use crate::slice::value as scalar_value;
use crate::{Actor, ColourMap, Error};

/// The 12 edges of a voxel (indexed in x-y-z binary corner order 0..8).
const VOXEL_EDGES: [[usize; 2]; 12] = [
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

impl Actor {
    /// An actor cutting `dataset` (`ImageData` or nested `MultiBlock` of them) by an
    /// arbitrary oriented plane `(origin, normal)`, colouring cut cells through `colour_map`
    /// by active cell scalars or interpolated point scalars (ADR-0047).
    ///
    /// # Errors
    ///
    /// [`Error::CameraNotFinite`] if `origin` or `normal` is non-finite,
    /// [`Error::NoDirection`] if `normal` is zero, [`Error::NotSliced`] for unsupported
    /// dataset kinds, [`Error::NoScalars`] / [`Error::ScalarComponents`] if active scalars
    /// are missing or multi-component, and [`Error::GridNotFinite`] for non-finite grids.
    pub fn oblique_slice(
        dataset: &DataObject,
        origin: [f64; 3],
        normal: [f64; 3],
        colour_map: &ColourMap,
    ) -> Result<Self, Error> {
        if !origin.iter().all(|c| c.is_finite()) || !normal.iter().all(|c| c.is_finite()) {
            return Err(Error::CameraNotFinite);
        }
        let Some(n) = unit(normal) else {
            return Err(Error::NoDirection);
        };
        let basis = plane_basis(n);
        let mut corners = Vec::new();
        let mut colours = Vec::new();
        slice_object_oblique(dataset, origin, n, basis, colour_map, &mut corners, &mut colours)?;
        Ok(Self::triangles(corners, colours))
    }
}

/// The plane's in-plane axes: `u` is `n × x`, or `n × y` when `n`'s x is strictly its largest
/// component, so that the reference is never parallel to `n`; `v` is `n × u`.
fn plane_basis(n: [f64; 3]) -> ([f64; 3], [f64; 3]) {
    let x_leads = n[0].abs() > n[1].abs().max(n[2].abs());
    let ref_v = if x_leads { [0.0, 1.0, 0.0] } else { [1.0, 0.0, 0.0] };
    let u = unit(cross(n, ref_v)).unwrap_or([1.0, 0.0, 0.0]);
    let v = cross(n, u);
    (u, v)
}

fn slice_object_oblique(
    dataset: &DataObject,
    origin: [f64; 3],
    normal: [f64; 3],
    basis: ([f64; 3], [f64; 3]),
    colour_map: &ColourMap,
    corners: &mut Vec<[f64; 3]>,
    colours: &mut Vec<[u8; 3]>,
) -> Result<(), Error> {
    let mut stack = vec![dataset];
    while let Some(current) = stack.pop() {
        match current {
            DataObject::Image(image) => {
                slice_image_oblique(image, origin, normal, basis, colour_map, corners, colours)?;
            }
            DataObject::Multi(block) => push_blocks_rev(block, &mut stack),
            DataObject::Poly(_) => return Err(Error::NotSliced("PolyData")),
            DataObject::Unstructured(_) => return Err(Error::NotSliced("UnstructuredGrid")),
            DataObject::Sparse(sparse) => {
                slice_sparse_oblique(sparse, origin, normal, basis, colour_map, corners, colours);
            }
        }
    }
    Ok(())
}

fn slice_sparse_oblique(
    sparse: &SparseVolume,
    plane_origin: [f64; 3],
    normal: [f64; 3],
    basis: ([f64; 3], [f64; 3]),
    colour_map: &ColourMap,
    out_corners: &mut Vec<[f64; 3]>,
    out_colours: &mut Vec<[u8; 3]>,
) {
    for (leaf_idx, &origin) in sparse.leaves().iter().enumerate() {
        let Some(vals) = sparse.leaf(leaf_idx) else { continue };
        for k in 0..8_usize {
            for j in 0..8_usize {
                for i in 0..8_usize {
                    let v0 = [
                        f64::from(origin[0]) + f64::from(u32::try_from(i).unwrap_or(0)),
                        f64::from(origin[1]) + f64::from(u32::try_from(j).unwrap_or(0)),
                        f64::from(origin[2]) + f64::from(u32::try_from(k).unwrap_or(0)),
                    ];
                    let val = f64::from(vals[i + j * 8 + k * 64]);
                    cut_unit_cube(
                        v0,
                        val,
                        (plane_origin, normal),
                        basis,
                        colour_map,
                        out_corners,
                        out_colours,
                    );
                }
            }
        }
    }
}

/// The offset of each of a voxel's 8 corners, in x-y-z binary order, x fastest.
const CORNERS: [[u8; 3]; 8] =
    [[0, 0, 0], [1, 0, 0], [0, 1, 0], [1, 1, 0], [0, 0, 1], [1, 0, 1], [0, 1, 1], [1, 1, 1]];

/// Each corner's signed distance from the plane through `origin` with unit `normal`.
fn plane_distances(pts: &[[f64; 3]; 8], origin: [f64; 3], normal: [f64; 3]) -> [f64; 8] {
    pts.map(|p| dot([p[0] - origin[0], p[1] - origin[1], p[2] - origin[2]], normal))
}

/// Cuts the voxel of corners `pts` at `dists` from the plane where each edge crosses it, a
/// corner on the plane counting as in front, colours each cut point by `colour_at` of the
/// edge's ends and the fraction along it, and fans the cut in `basis`' angular order.
fn cut_box(
    pts: &[[f64; 3]; 8],
    dists: &[f64; 8],
    colour_at: impl Fn(usize, usize, f64) -> [u8; 3],
    basis: ([f64; 3], [f64; 3]),
    out_corners: &mut Vec<[f64; 3]>,
    out_colours: &mut Vec<[u8; 3]>,
) {
    let mut hits: Vec<([f64; 3], [u8; 3])> = Vec::with_capacity(6);
    for [a, b] in VOXEL_EDGES {
        let (da, db) = (dists[a], dists[b]);
        if (da >= 0.0) == (db >= 0.0) {
            continue;
        }
        let t = da / (da - db);
        let pos = [
            pts[a][0] + t * (pts[b][0] - pts[a][0]),
            pts[a][1] + t * (pts[b][1] - pts[a][1]),
            pts[a][2] + t * (pts[b][2] - pts[a][2]),
        ];
        hits.push((pos, colour_at(a, b, t)));
    }
    emit_sorted_fan(&mut hits, basis, out_corners, out_colours);
}

fn cut_unit_cube(
    v0: [f64; 3],
    scalar: f64,
    plane: ([f64; 3], [f64; 3]),
    basis: ([f64; 3], [f64; 3]),
    colour_map: &ColourMap,
    out_corners: &mut Vec<[f64; 3]>,
    out_colours: &mut Vec<[u8; 3]>,
) {
    let pts = CORNERS
        .map(|c| [v0[0] + f64::from(c[0]), v0[1] + f64::from(c[1]), v0[2] + f64::from(c[2])]);
    let dists = plane_distances(&pts, plane.0, plane.1);
    let col = colour_map.colour(scalar);
    cut_box(&pts, &dists, |_, _, _| col, basis, out_corners, out_colours);
}

fn push_blocks_rev<'a>(block: &'a MultiBlock, stack: &mut Vec<&'a DataObject>) {
    stack.extend(block.blocks().iter().rev().map(|b| b.data()));
}

enum ObliqueScalars<'a> {
    Cell(&'a DataArray),
    Point(&'a DataArray),
}

fn resolve_oblique_scalars(image: &ImageData) -> Result<ObliqueScalars<'_>, Error> {
    if let Some(arr) = image.cell_data().active(Attribute::Scalars) {
        if arr.components() != 1 {
            return Err(Error::ScalarComponents(arr.components()));
        }
        return Ok(ObliqueScalars::Cell(arr.data()));
    }
    if let Some(arr) = image.point_data().active(Attribute::Scalars) {
        if arr.components() != 1 {
            return Err(Error::ScalarComponents(arr.components()));
        }
        return Ok(ObliqueScalars::Point(arr.data()));
    }
    Err(Error::NoScalars)
}

fn slice_image_oblique(
    image: &ImageData,
    plane_origin: [f64; 3],
    normal: [f64; 3],
    basis: ([f64; 3], [f64; 3]),
    colour_map: &ColourMap,
    out_corners: &mut Vec<[f64; 3]>,
    out_colours: &mut Vec<[u8; 3]>,
) -> Result<(), Error> {
    let orig = image.origin();
    let sp = image.spacing();
    if !orig.iter().all(|c| c.is_finite()) || !sp.iter().all(|c| c.is_finite()) {
        return Err(Error::GridNotFinite);
    }
    let scalars = resolve_oblique_scalars(image)?;
    let [nx, ny, nz] = image.dimensions();
    if nx < 2 || ny < 2 || nz < 2 {
        return Ok(());
    }
    let (cx, cy, cz) = (nx - 1, ny - 1, nz - 1);
    for k in 0..cz {
        for j in 0..cy {
            for i in 0..cx {
                let cid = i + j * cx + k * cx * cy;
                cut_voxel(
                    [i, j, k],
                    cid,
                    [nx, ny],
                    orig,
                    sp,
                    plane_origin,
                    normal,
                    basis,
                    &scalars,
                    colour_map,
                    out_corners,
                    out_colours,
                );
            }
        }
    }
    Ok(())
}

#[expect(clippy::too_many_arguments, reason = "internal voxel-plane cutter avoids extra wrapper")]
fn cut_voxel(
    ijk: [usize; 3],
    cid: usize,
    nxy: [usize; 2],
    orig: [f64; 3],
    sp: [f64; 3],
    plane_origin: [f64; 3],
    normal: [f64; 3],
    basis: ([f64; 3], [f64; 3]),
    scalars: &ObliqueScalars<'_>,
    colour_map: &ColourMap,
    out_corners: &mut Vec<[f64; 3]>,
    out_colours: &mut Vec<[u8; 3]>,
) {
    let corner_ijk = CORNERS.map(|c| {
        [ijk[0] + usize::from(c[0]), ijk[1] + usize::from(c[1]), ijk[2] + usize::from(c[2])]
    });
    let pts = corner_ijk.map(|c| {
        [
            orig[0] + f64::from(u32::try_from(c[0]).unwrap_or(u32::MAX)) * sp[0],
            orig[1] + f64::from(u32::try_from(c[1]).unwrap_or(u32::MAX)) * sp[1],
            orig[2] + f64::from(u32::try_from(c[2]).unwrap_or(u32::MAX)) * sp[2],
        ]
    });
    let dists = plane_distances(&pts, plane_origin, normal);
    match scalars {
        ObliqueScalars::Cell(data) => {
            let col = colour_map.colour(scalar_value(data, cid));
            cut_box(&pts, &dists, |_, _, _| col, basis, out_corners, out_colours);
        }
        ObliqueScalars::Point(data) => {
            let pvals = corner_ijk
                .map(|c| scalar_value(data, c[0] + c[1] * nxy[0] + c[2] * nxy[0] * nxy[1]));
            let colour_at = |a: usize, b: usize, t: f64| {
                colour_map.colour(pvals[a] + t * (pvals[b] - pvals[a]))
            };
            cut_box(&pts, &dists, colour_at, basis, out_corners, out_colours);
        }
    }
}

fn emit_sorted_fan(
    hits: &mut [([f64; 3], [u8; 3])],
    basis: ([f64; 3], [f64; 3]),
    out_corners: &mut Vec<[f64; 3]>,
    out_colours: &mut Vec<[u8; 3]>,
) {
    if hits.len() < 3 {
        return;
    }
    let inv = 1.0 / f64::from(u32::try_from(hits.len()).unwrap_or(1));
    let mut center = [0.0_f64; 3];
    for &(p, _) in hits.iter() {
        center[0] += p[0] * inv;
        center[1] += p[1] * inv;
        center[2] += p[2] * inv;
    }
    let (u, v) = basis;
    hits.sort_by(|a, b| {
        let ang = |p: [f64; 3]| {
            let d = [p[0] - center[0], p[1] - center[1], p[2] - center[2]];
            dot(d, v).atan2(dot(d, u))
        };
        ang(a.0).total_cmp(&ang(b.0))
    });
    for i in 1..(hits.len() - 1) {
        out_corners.push(hits[0].0);
        out_corners.push(hits[i].0);
        out_corners.push(hits[i + 1].0);
        out_colours.push(hits[0].1);
        out_colours.push(hits[i].1);
        out_colours.push(hits[i + 1].1);
    }
}
