//! `Glyph`: places scaled and oriented copies of a template `PolyData` at points of a
//! dataset (ADR-0033).

use std::sync::Arc;

use rayon::prelude::*;
use viskit_core::{
    Association, Attribute, Attributes, CellArray, DataArray, ImageData, Points, PolyData,
    UnstructuredGrid,
};

use crate::gather::{gather_attributes, resolve_scalar, scalar_as_f64};
use crate::grid::{image_points_f64, mesh_point_xyz};
use crate::{Error, Filter, ScalarSource};

/// Which three-component point array provides orientation vectors for [`Glyph`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VectorSource {
    /// The active `Vectors` array on `point_data`.
    ActiveVectors,
    /// The active `Normals` array on `point_data`.
    ActiveNormals,
    /// A named three-component array on `point_data`.
    Named(String),
}

/// How [`Glyph`] scales its template `PolyData` at each point.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScaleMode {
    /// Scales uniformly by `scale_factor`.
    Off,
    /// Multiplies `scale_factor` by a single-component `Point` scalar array (`<= 0` skipped).
    Scalar(ScalarSource),
    /// Multiplies `scale_factor` by the orientation vector norm (`<= 0` skipped).
    VectorMagnitude,
}

/// Places scaled and oriented copies of a source `PolyData` at points of `ImageData`,
/// `UnstructuredGrid` or `PolyData` (ADR-0033).
#[derive(Debug, Clone, PartialEq)]
pub struct Glyph {
    source: PolyData,
    scale_mode: ScaleMode,
    scale_factor: f64,
    orient: Option<VectorSource>,
}

impl Glyph {
    /// Creates a glyph filter placing `source` uniformly (`scale_mode = Off`,
    /// `scale_factor = 1.0`, `orient = None`).
    #[must_use]
    pub fn new(source: PolyData) -> Self {
        Self { source, scale_mode: ScaleMode::Off, scale_factor: 1.0, orient: None }
    }

    /// Selects how each point scales `source`.
    #[must_use]
    pub fn scale_mode(mut self, mode: ScaleMode) -> Self {
        self.scale_mode = mode;
        self
    }

    /// Sets the uniform scale multiplier (default: `1.0`).
    ///
    /// # Errors
    ///
    /// [`Error::NonFiniteScaleFactor`] if `factor` is `NaN` or infinite.
    pub fn scale_factor(mut self, factor: f64) -> Result<Self, Error> {
        if !factor.is_finite() {
            return Err(Error::NonFiniteScaleFactor(factor));
        }
        self.scale_factor = factor;
        Ok(self)
    }

    /// Selects the 3-component point array whose direction aligns the template `+X` axis, or
    /// `None` to leave glyphs unrotated (default: `None`).
    #[must_use]
    pub fn orient(mut self, source: Option<VectorSource>) -> Self {
        self.orient = source;
        self
    }
}

impl Filter<ImageData> for Glyph {
    type Output = PolyData;

    fn execute(&self, input: &ImageData) -> Result<PolyData, Error> {
        let pt_ids: Vec<usize> = (0..input.n_points()).collect();
        let points = image_points_f64(input, &pt_ids)?;
        glyph_dataset(self, &points, input.point_data(), input.field_data(), false)
    }
}

impl Filter<UnstructuredGrid> for Glyph {
    type Output = PolyData;

    fn execute(&self, input: &UnstructuredGrid) -> Result<PolyData, Error> {
        let f32_out = matches!(input.points().data(), DataArray::F32(_));
        glyph_dataset(self, input.points(), input.point_data(), input.field_data(), f32_out)
    }
}

impl Filter<PolyData> for Glyph {
    type Output = PolyData;

    fn execute(&self, input: &PolyData) -> Result<PolyData, Error> {
        let f32_out = matches!(input.points().data(), DataArray::F32(_));
        glyph_dataset(self, input.points(), input.point_data(), input.field_data(), f32_out)
    }
}

const IDENTITY_ROT: [[f64; 3]; 3] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

#[derive(Clone, Copy)]
struct GlyphInstance {
    input_point: usize,
    pos: [f64; 3],
    scale: f64,
    rot: [[f64; 3]; 3],
}

fn resolve_vector_array<'a>(
    point_data: &'a Attributes,
    source: &VectorSource,
) -> Result<&'a DataArray, Error> {
    let array = match source {
        VectorSource::ActiveVectors => {
            point_data.active(Attribute::Vectors).ok_or(Error::MissingActiveVectors)?
        }
        VectorSource::ActiveNormals => {
            point_data.active(Attribute::Normals).ok_or(Error::MissingActiveNormals)?
        }
        VectorSource::Named(name) => point_data.get(name).ok_or_else(|| Error::MissingArray {
            association: Association::Point,
            name: name.clone(),
        })?,
    };
    if array.components() != 3 {
        return Err(Error::VectorComponents {
            name: array.name().to_owned(),
            components: array.components(),
        });
    }
    Ok(array.data())
}

fn resolve_glyph_arrays<'a>(
    glyph: &Glyph,
    point_data: &'a Attributes,
) -> Result<(Option<&'a DataArray>, Option<&'a DataArray>), Error> {
    let scalar = match &glyph.scale_mode {
        ScaleMode::Off => None,
        ScaleMode::Scalar(src) => {
            let assoc = match src {
                ScalarSource::Active(a) | ScalarSource::Named(a, _) => *a,
            };
            if matches!(assoc, Association::Cell) {
                return Err(Error::UnsupportedAssociation { filter: "Glyph", association: assoc });
            }
            let (_, data) = resolve_scalar(point_data, point_data, src)?;
            Some(data)
        }
        ScaleMode::VectorMagnitude => {
            if glyph.orient.is_none() {
                return Err(Error::VectorMagnitudeWithoutOrient);
            }
            None
        }
    };
    let vector =
        glyph.orient.as_ref().map(|vs| resolve_vector_array(point_data, vs)).transpose()?;
    Ok((scalar, vector))
}

/// The shortest-arc rotation taking +X to the unit vector `dir`: `I + K + K² / (1 + c)`, `K`
/// the cross-product matrix of `X × dir` and `c = dir[0]`. Toward -X, `1 / (1 + c)` is
/// `(1 - c) / (dir[1]² + dir[2]²)`, which overflows as the squares underflow; there the terms
/// are `u² (1 - c)`, `u w (1 - c)` and `w² (1 - c)`, `(u, w)` the unit vector along
/// `(dir[1], dir[2])`, found by scaling by the larger before squaring.
fn rotation_from_x(dir: [f64; 3]) -> [[f64; 3]; 3] {
    let [c, y, z] = dir;
    let [yy, yz, zz] = if c.is_sign_negative() {
        let larger = y.abs().max(z.abs());
        if larger == 0.0 {
            return [[-1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, -1.0]];
        }
        let [a, b] = [y / larger, z / larger];
        let r = (a * a + b * b).sqrt();
        let [u, w] = [a / r, b / r];
        [u * u * (1.0 - c), u * w * (1.0 - c), w * w * (1.0 - c)]
    } else {
        let inv = 1.0 / (1.0 + c);
        [y * y * inv, y * z * inv, z * z * inv]
    };
    [[c, -y, -z], [y, 1.0 - yy, -yz], [z, -yz, 1.0 - zz]]
}

fn build_instance(
    idx: usize,
    points: &Points,
    glyph: &Glyph,
    scalar: Option<&DataArray>,
    vector: Option<&DataArray>,
) -> Option<GlyphInstance> {
    let pos = mesh_point_xyz(points, idx);
    if !pos[0].is_finite() || !pos[1].is_finite() || !pos[2].is_finite() {
        return None;
    }
    let (rot, mag) = match vector {
        Some(vdata) => {
            let base = idx * 3;
            let [vx, vy, vz] = [
                scalar_as_f64(vdata, base),
                scalar_as_f64(vdata, base + 1),
                scalar_as_f64(vdata, base + 2),
            ];
            if !(vx.is_finite() && vy.is_finite() && vz.is_finite()) {
                return None;
            }
            // Scaled by its largest component first, so that no square overflows or
            // underflows; the length itself may still overflow, and is then judged as a scale.
            let larger = vx.abs().max(vy.abs()).max(vz.abs());
            if larger > 0.0 {
                let [a, b, c] = [vx / larger, vy / larger, vz / larger];
                let r = (a * a + b * b + c * c).sqrt();
                (rotation_from_x([a / r, b / r, c / r]), larger * r)
            } else {
                (IDENTITY_ROT, 0.0)
            }
        }
        None => (IDENTITY_ROT, 0.0),
    };
    let scale = match &glyph.scale_mode {
        ScaleMode::Off => glyph.scale_factor,
        ScaleMode::Scalar(_) => scalar.map_or(0.0, |s| scalar_as_f64(s, idx)) * glyph.scale_factor,
        ScaleMode::VectorMagnitude => mag * glyph.scale_factor,
    };
    if !scale.is_finite() || scale <= 0.0 {
        return None;
    }
    Some(GlyphInstance { input_point: idx, pos, scale, rot })
}

fn fill_transformed<T: Copy + Default + Send>(
    source_pts: &[[f64; 3]],
    instances: &[GlyphInstance],
    convert: impl Fn(f64) -> T + Sync,
) -> Vec<T> {
    let sp_len = source_pts.len();
    let mut flat = vec![T::default(); instances.len() * sp_len * 3];
    flat.par_chunks_exact_mut(sp_len * 3).zip(instances.par_iter()).for_each(|(dst, inst)| {
        for (k, &s) in source_pts.iter().enumerate() {
            let r = &inst.rot;
            let base = k * 3;
            for axis in 0..3 {
                let rot_c = r[axis][0] * s[0] + r[axis][1] * s[1] + r[axis][2] * s[2];
                dst[base + axis] = convert(inst.pos[axis] + inst.scale * rot_c);
            }
        }
    });
    flat
}

fn transform_points(
    source_pts: &[[f64; 3]],
    instances: &[GlyphInstance],
    f32_out: bool,
) -> Result<Points, Error> {
    if f32_out {
        #[expect(
            clippy::cast_possible_truncation,
            reason = "preserving Float32 input point storage"
        )]
        let flat = fill_transformed(source_pts, instances, |v| v as f32);
        Ok(Points::new(DataArray::F32(Arc::from(flat)))?)
    } else {
        let flat = fill_transformed(source_pts, instances, |v| v);
        Ok(Points::new(DataArray::F64(Arc::from(flat)))?)
    }
}

fn replicate_cell_bucket(
    src: &CellArray,
    n_inst: usize,
    src_n_pts: usize,
) -> Result<CellArray, Error> {
    if src.is_empty() || n_inst == 0 {
        return Ok(CellArray::empty());
    }
    let src_conn = src.connectivity();
    let src_off = src.offsets();
    let n_cells = src.len();
    let conn_per = src_conn.len();
    let mut offsets = vec![0_i64; 1 + n_inst * n_cells];
    offsets[1..].par_chunks_exact_mut(n_cells).enumerate().for_each(|(inst, dst)| {
        let base_off = i64::try_from(inst * conn_per).unwrap_or(i64::MAX);
        for (c, slot) in dst.iter_mut().enumerate() {
            *slot = src_off[c + 1] + base_off;
        }
    });
    let mut conn = vec![0_i64; n_inst * conn_per];
    // Cells of no point have no connectivity to copy, and chunks of none cannot be made.
    if conn_per > 0 {
        conn.par_chunks_exact_mut(conn_per).enumerate().for_each(|(inst, dst)| {
            let pt_off = i64::try_from(inst * src_n_pts).unwrap_or(i64::MAX);
            for (k, slot) in dst.iter_mut().enumerate() {
                *slot = src_conn[k] + pt_off;
            }
        });
    }
    Ok(CellArray::new(Arc::from(offsets), Arc::from(conn))?)
}

fn gather_glyph_cell_data(source: &PolyData, n_inst: usize) -> Result<Attributes, Error> {
    if source.cell_data().is_empty() {
        return Ok(Attributes::new());
    }
    let (nv, nl, np, ns) =
        (source.verts().len(), source.lines().len(), source.polys().len(), source.strips().len());
    let mut indices = Vec::with_capacity(n_inst * (nv + nl + np + ns));
    for range in [0..nv, nv..nv + nl, nv + nl..nv + nl + np, nv + nl + np..nv + nl + np + ns] {
        for _ in 0..n_inst {
            indices.extend(range.clone());
        }
    }
    gather_attributes(source.cell_data(), &indices)
}

fn glyph_dataset(
    glyph: &Glyph,
    points: &Points,
    point_data: &Attributes,
    field_data: &Attributes,
    f32_out: bool,
) -> Result<PolyData, Error> {
    let (scalar, vector) = resolve_glyph_arrays(glyph, point_data)?;
    let src_n_pts = glyph.source.n_points();
    if points.is_empty() || src_n_pts == 0 {
        let empty_pts =
            if f32_out { DataArray::F32(Arc::from([])) } else { DataArray::F64(Arc::from([])) };
        return Ok(PolyData::new(
            Points::new(empty_pts)?,
            CellArray::empty(),
            CellArray::empty(),
            CellArray::empty(),
            CellArray::empty(),
        )?
        .with_point_data(gather_attributes(point_data, &[])?)?
        .with_cell_data(gather_attributes(glyph.source.cell_data(), &[])?)?
        .with_field_data(field_data.clone()));
    }
    let instances: Vec<GlyphInstance> = (0..points.len())
        .into_par_iter()
        .filter_map(|idx| build_instance(idx, points, glyph, scalar, vector))
        .collect();
    let src_pts: Vec<[f64; 3]> =
        (0..src_n_pts).map(|i| mesh_point_xyz(glyph.source.points(), i)).collect();
    let out_pts = transform_points(&src_pts, &instances, f32_out)?;
    let n_inst = instances.len();
    let verts = replicate_cell_bucket(glyph.source.verts(), n_inst, src_n_pts)?;
    let lines = replicate_cell_bucket(glyph.source.lines(), n_inst, src_n_pts)?;
    let polys = replicate_cell_bucket(glyph.source.polys(), n_inst, src_n_pts)?;
    let strips = replicate_cell_bucket(glyph.source.strips(), n_inst, src_n_pts)?;
    let pt_gather: Vec<usize> = instances
        .iter()
        .flat_map(|inst| std::iter::repeat_n(inst.input_point, src_n_pts))
        .collect();
    let out_pd = gather_attributes(point_data, &pt_gather)?;
    let out_cd = gather_glyph_cell_data(&glyph.source, n_inst)?;
    Ok(PolyData::new(out_pts, verts, lines, polys, strips)?
        .with_point_data(out_pd)?
        .with_cell_data(out_cd)?
        .with_field_data(field_data.clone()))
}

#[cfg(test)]
mod tests {
    use viskit_core::Array;

    use super::*;

    fn empty_poly() -> PolyData {
        PolyData::new(
            Points::new(DataArray::F64(Arc::from([]))).expect("p"),
            CellArray::empty(),
            CellArray::empty(),
            CellArray::empty(),
            CellArray::empty(),
        )
        .expect("pd")
    }

    #[test]
    fn rotation_from_x_is_orthonormal_and_maps_x_to_target() {
        let raw_dirs: [[f64; 3]; 10] = [
            [1.0, 0.0, 0.0],
            [-1.0, 0.0, 0.0],
            [-1.0, 1e-7, 0.0],
            [-1.0, 0.0, 1e-7],
            [-1.0, 1e-13, 0.0],
            [-0.8, 0.3, -0.5],
            [0.0, 1.0, 0.0],
            [0.0, 0.0, -1.0],
            [1.0, 2.0, 3.0],
            [1.0, 1e-6, -2e-6],
        ];
        for raw in raw_dirs {
            let len = (raw[0] * raw[0] + raw[1] * raw[1] + raw[2] * raw[2]).sqrt();
            let d = [raw[0] / len, raw[1] / len, raw[2] / len];
            let r = rotation_from_x(d);
            for c in 0..3 {
                assert!((r[c][0] - d[c]).abs() < 1e-12);
            }
            for i in 0..3 {
                for j in 0..3 {
                    let dot: f64 = (0..3).map(|k| r[k][i] * r[k][j]).sum();
                    let want = if i == j { 1.0 } else { 0.0 };
                    assert!((dot - want).abs() < 1e-12);
                }
            }
            let det = r[0][0] * (r[1][1] * r[2][2] - r[1][2] * r[2][1])
                - r[0][1] * (r[1][0] * r[2][2] - r[1][2] * r[2][0])
                + r[0][2] * (r[1][0] * r[2][1] - r[1][1] * r[2][0]);
            assert!((det - 1.0).abs() < 1e-12);
        }
        let near = rotation_from_x([1.0 / (1.0 + 1e-12_f64).sqrt(), 1e-6, 0.0]);
        assert!((near[1][1] - 1.0).abs() < 1e-10 && (near[2][2] - 1.0).abs() < 1e-10);
    }

    #[test]
    fn rotation_toward_minus_x_stays_orthonormal_as_its_yz_part_vanishes() {
        // The yz part normal, subnormal once squared, subnormal itself, and zero.
        for yz in [1e-3_f64, 1e-100, 1e-154, 1e-160, 1e-310, 0.0] {
            for [y, z] in [[yz, 0.0], [0.0, -yz], [yz, yz]] {
                let d = [-(1.0 - y * y - z * z).sqrt(), y, z];
                let r = rotation_from_x(d);
                assert!(r.iter().flatten().all(|v| v.is_finite()), "{d:?}: {r:?}");
                for c in 0..3 {
                    assert!((r[c][0] - d[c]).abs() < 1e-12, "{d:?}: {r:?}");
                }
                for i in 0..3 {
                    for j in 0..3 {
                        let dot: f64 = (0..3).map(|k| r[k][i] * r[k][j]).sum();
                        let want = if i == j { 1.0 } else { 0.0 };
                        assert!((dot - want).abs() < 1e-12, "{d:?}: {r:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn constructor_and_validation_refuse_invalid_parameters() {
        let src = empty_poly();
        assert!(matches!(
            Glyph::new(src.clone()).scale_factor(f64::NAN),
            Err(Error::NonFiniteScaleFactor(v)) if v.is_nan()
        ));
        assert_eq!(
            Glyph::new(src.clone()).scale_factor(f64::INFINITY),
            Err(Error::NonFiniteScaleFactor(f64::INFINITY))
        );
        let img = ImageData::new([2, 2, 2], [0.0; 3], [1.0; 3]).expect("i");
        assert_eq!(
            Glyph::new(src.clone()).scale_mode(ScaleMode::VectorMagnitude).execute(&img),
            Err(Error::VectorMagnitudeWithoutOrient)
        );
        assert_eq!(
            Glyph::new(src.clone())
                .scale_mode(ScaleMode::Scalar(ScalarSource::Active(Association::Cell)))
                .execute(&img),
            Err(Error::UnsupportedAssociation { filter: "Glyph", association: Association::Cell })
        );
        assert_eq!(
            Glyph::new(src.clone()).orient(Some(VectorSource::ActiveVectors)).execute(&img),
            Err(Error::MissingActiveVectors)
        );
        assert_eq!(
            Glyph::new(src.clone()).orient(Some(VectorSource::ActiveNormals)).execute(&img),
            Err(Error::MissingActiveNormals)
        );
        assert_eq!(
            Glyph::new(src.clone()).orient(Some(VectorSource::Named("v".to_owned()))).execute(&img),
            Err(Error::MissingArray { association: Association::Point, name: "v".to_owned() })
        );
        let mut pd = Attributes::new();
        pd.push(Array::new("bad", 2, DataArray::F64(Arc::from(vec![0.0; 16]))).expect("b"));
        let img2 = img.with_point_data(pd).expect("pd");
        assert_eq!(
            Glyph::new(src).orient(Some(VectorSource::Named("bad".to_owned()))).execute(&img2),
            Err(Error::VectorComponents { name: "bad".to_owned(), components: 2 })
        );
    }
}
