//! Implicit-function slicing and clipping (`Sphere`, `Cylinder`, `ImplicitSlice`, `ImplicitClip`,
//! ADR-0046).

use std::sync::Arc;

use rayon::prelude::*;
use viskit_core::{Array, Association, DataArray, ImageData, PolyData, UnstructuredGrid};

use crate::grid::{IndexedCell, mesh_point_xyz, poly_cells};
use crate::marching_cubes::extract_image_surfaces;
use crate::slice_mesh::{ContourMeshInput, contour_indexed_cells};
use crate::{Clip, Error, Filter, ScalarSource};

/// An implicit sphere defined by signed distance `|p - center| - radius` (ADR-0046).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sphere {
    center: [f64; 3],
    radius: f64,
}

impl Sphere {
    /// Creates a sphere with finite `center` and finite positive `radius`.
    ///
    /// # Errors
    ///
    /// [`Error::NonFiniteOrigin`] if `center` is non-finite, and [`Error::InvalidVoxelSize`]
    /// if `radius` is not finite and positive.
    pub fn new(center: [f64; 3], radius: f64) -> Result<Self, Error> {
        if !center.iter().all(|c| c.is_finite()) {
            return Err(Error::NonFiniteOrigin);
        }
        if !radius.is_finite() || radius <= 0.0 {
            return Err(Error::InvalidVoxelSize(radius));
        }
        Ok(Self { center, radius })
    }

    /// Signed distance from `p` to the sphere surface (negative inside, positive outside).
    #[must_use]
    pub fn evaluate(&self, p: [f64; 3]) -> f64 {
        let dx = p[0] - self.center[0];
        let dy = p[1] - self.center[1];
        let dz = p[2] - self.center[2];
        (dx * dx + dy * dy + dz * dz).sqrt() - self.radius
    }
}

/// An infinite implicit cylinder defined by `center`, unit `axis` and `radius` (ADR-0046).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Cylinder {
    center: [f64; 3],
    axis: [f64; 3],
    radius: f64,
}

impl Cylinder {
    /// Creates an infinite cylinder with finite `center`, non-zero finite `axis` and positive
    /// `radius`.
    ///
    /// # Errors
    ///
    /// [`Error::NonFinitePlane`] if `center` or `axis` is non-finite, [`Error::ZeroNormal`]
    /// if `axis` is zero, and [`Error::InvalidVoxelSize`] if `radius` is not finite positive.
    pub fn new(center: [f64; 3], axis: [f64; 3], radius: f64) -> Result<Self, Error> {
        if !center.iter().all(|c| c.is_finite()) || !axis.iter().all(|c| c.is_finite()) {
            return Err(Error::NonFinitePlane);
        }
        let len = (axis[0] * axis[0] + axis[1] * axis[1] + axis[2] * axis[2]).sqrt();
        if len == 0.0 || !len.is_finite() {
            return Err(Error::ZeroNormal);
        }
        if !radius.is_finite() || radius <= 0.0 {
            return Err(Error::InvalidVoxelSize(radius));
        }
        Ok(Self { center, axis: [axis[0] / len, axis[1] / len, axis[2] / len], radius })
    }

    /// Signed distance from `p` to the cylinder surface (negative inside, positive outside).
    #[must_use]
    pub fn evaluate(&self, p: [f64; 3]) -> f64 {
        let r = [p[0] - self.center[0], p[1] - self.center[1], p[2] - self.center[2]];
        let proj = r[0] * self.axis[0] + r[1] * self.axis[1] + r[2] * self.axis[2];
        let perp =
            [r[0] - proj * self.axis[0], r[1] - proj * self.axis[1], r[2] - proj * self.axis[2]];
        (perp[0] * perp[0] + perp[1] * perp[1] + perp[2] * perp[2]).sqrt() - self.radius
    }
}

/// Supported analytic implicit functions for [`ImplicitSlice`] and [`ImplicitClip`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ImplicitFunction {
    /// A sphere signed distance function.
    Sphere(Sphere),
    /// An infinite cylinder signed distance function.
    Cylinder(Cylinder),
}

impl ImplicitFunction {
    /// Evaluates the implicit signed distance at `p`.
    #[must_use]
    pub fn evaluate(&self, p: [f64; 3]) -> f64 {
        match self {
            Self::Sphere(s) => s.evaluate(p),
            Self::Cylinder(c) => c.evaluate(p),
        }
    }
}

/// Slices a dataset along the zero level set (or caller offsets) of an [`ImplicitFunction`]
/// into a [`PolyData`] (ADR-0046).
#[derive(Debug, Clone, PartialEq)]
pub struct ImplicitSlice {
    function: ImplicitFunction,
    offsets: Vec<f64>,
}

impl ImplicitSlice {
    /// Slices at the zero level set (`f(p) = 0`).
    #[must_use]
    pub fn new(function: ImplicitFunction) -> Self {
        Self { function, offsets: vec![0.0] }
    }

    /// Slices at each finite level in `offsets`.
    ///
    /// # Errors
    ///
    /// [`Error::NoSliceOffsets`] if empty, and [`Error::NonFiniteOffset`] if any offset is
    /// non-finite.
    pub fn offsets(
        function: ImplicitFunction,
        offsets: impl IntoIterator<Item = f64>,
    ) -> Result<Self, Error> {
        let collected: Vec<f64> = offsets.into_iter().collect();
        if collected.is_empty() {
            return Err(Error::NoSliceOffsets);
        }
        for &v in &collected {
            if !v.is_finite() {
                return Err(Error::NonFiniteOffset(v));
            }
        }
        Ok(Self { function, offsets: collected })
    }
}

impl Filter<ImageData> for ImplicitSlice {
    type Output = PolyData;

    fn execute(&self, input: &ImageData) -> Result<PolyData, Error> {
        let dims = input.dimensions();
        if dims[0] < 2 || dims[1] < 2 || dims[2] < 2 {
            return Err(Error::NotThreeDimensional(dims));
        }
        let [nx, ny, _] = dims;
        let origin = input.origin();
        let spacing = input.spacing();
        let func = self.function;
        extract_image_surfaces(input, &self.offsets, |pt| {
            let i = pt % nx;
            let j = (pt / nx) % ny;
            let k = pt / (nx * ny);
            let p = [
                origin[0] + f64::from(u32::try_from(i).unwrap_or(u32::MAX)) * spacing[0],
                origin[1] + f64::from(u32::try_from(j).unwrap_or(u32::MAX)) * spacing[1],
                origin[2] + f64::from(u32::try_from(k).unwrap_or(u32::MAX)) * spacing[2],
            ];
            func.evaluate(p)
        })
    }
}

impl Filter<UnstructuredGrid> for ImplicitSlice {
    type Output = PolyData;

    fn execute(&self, input: &UnstructuredGrid) -> Result<PolyData, Error> {
        let values: Vec<f64> = (0..input.n_points())
            .into_par_iter()
            .map(|p| self.function.evaluate(mesh_point_xyz(input.points(), p)))
            .collect();
        let cells: Vec<IndexedCell<'_>> = input
            .types()
            .iter()
            .zip(input.cells().iter())
            .map(|(&cell_type, points)| IndexedCell { cell_type, points })
            .collect();
        contour_indexed_cells(&ContourMeshInput {
            points: input.points(),
            point_data: input.point_data(),
            cell_data: input.cell_data(),
            field_data: input.field_data(),
            cells: &cells,
            values: &values,
            offsets: &self.offsets,
        })
    }
}

impl Filter<PolyData> for ImplicitSlice {
    type Output = PolyData;

    fn execute(&self, input: &PolyData) -> Result<PolyData, Error> {
        let values: Vec<f64> = (0..input.n_points())
            .into_par_iter()
            .map(|p| self.function.evaluate(mesh_point_xyz(input.points(), p)))
            .collect();
        let cells = poly_cells(input);
        contour_indexed_cells(&ContourMeshInput {
            points: input.points(),
            point_data: input.point_data(),
            cell_data: input.cell_data(),
            field_data: input.field_data(),
            cells: &cells,
            values: &values,
            offsets: &self.offsets,
        })
    }
}

const IMPLICIT_TEMP_NAME: &str = "__viskit_implicit_sdf__";

/// Clips a dataset against the zero level set of an [`ImplicitFunction`] (`f(p) >= 0` kept
/// by default, or `f(p) <= 0` when `.invert(true)` is set; ADR-0046).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ImplicitClip {
    function: ImplicitFunction,
    invert: bool,
}

impl ImplicitClip {
    /// Creates an implicit clip keeping `f(p) >= 0` by default.
    #[must_use]
    pub const fn new(function: ImplicitFunction) -> Self {
        Self { function, invert: false }
    }

    /// Inverts the kept side (`f(p) <= 0` when `true`).
    #[must_use]
    pub const fn invert(mut self, invert: bool) -> Self {
        self.invert = invert;
        self
    }
}

fn strip_temp_attr(attrs: &viskit_core::Attributes) -> viskit_core::Attributes {
    let mut out = viskit_core::Attributes::new();
    for arr in attrs.arrays() {
        if arr.name() != IMPLICIT_TEMP_NAME {
            out.push(arr.clone());
        }
    }
    out
}

impl Filter<UnstructuredGrid> for ImplicitClip {
    type Output = UnstructuredGrid;

    fn execute(&self, input: &UnstructuredGrid) -> Result<UnstructuredGrid, Error> {
        let vals: Vec<f64> = (0..input.n_points())
            .into_par_iter()
            .map(|p| self.function.evaluate(mesh_point_xyz(input.points(), p)))
            .collect();
        let mut pd = input.point_data().clone();
        pd.push(Array::new(IMPLICIT_TEMP_NAME, 1, DataArray::F64(Arc::from(vals)))?);
        let tagged = UnstructuredGrid::new(
            input.points().clone(),
            input.cells().clone(),
            Arc::from(input.types()),
        )?
        .with_point_data(pd)?
        .with_cell_data(input.cell_data().clone())?
        .with_field_data(input.field_data().clone());
        let clip = Clip::scalar(
            ScalarSource::Named(Association::Point, IMPLICIT_TEMP_NAME.to_owned()),
            0.0,
        )?
        .invert(self.invert);
        let clipped = clip.execute(&tagged)?;
        let clean_pd = strip_temp_attr(clipped.point_data());
        Ok(UnstructuredGrid::new(
            clipped.points().clone(),
            clipped.cells().clone(),
            Arc::from(clipped.types()),
        )?
        .with_point_data(clean_pd)?
        .with_cell_data(clipped.cell_data().clone())?
        .with_field_data(clipped.field_data().clone()))
    }
}

impl Filter<PolyData> for ImplicitClip {
    type Output = PolyData;

    fn execute(&self, input: &PolyData) -> Result<PolyData, Error> {
        let vals: Vec<f64> = (0..input.n_points())
            .into_par_iter()
            .map(|p| self.function.evaluate(mesh_point_xyz(input.points(), p)))
            .collect();
        let mut pd = input.point_data().clone();
        pd.push(Array::new(IMPLICIT_TEMP_NAME, 1, DataArray::F64(Arc::from(vals)))?);
        let tagged = PolyData::new(
            input.points().clone(),
            input.verts().clone(),
            input.lines().clone(),
            input.polys().clone(),
            input.strips().clone(),
        )?
        .with_point_data(pd)?
        .with_cell_data(input.cell_data().clone())?
        .with_field_data(input.field_data().clone());
        let clip = Clip::scalar(
            ScalarSource::Named(Association::Point, IMPLICIT_TEMP_NAME.to_owned()),
            0.0,
        )?
        .invert(self.invert);
        let clipped = clip.execute(&tagged)?;
        let clean_pd = strip_temp_attr(clipped.point_data());
        Ok(PolyData::new(
            clipped.points().clone(),
            clipped.verts().clone(),
            clipped.lines().clone(),
            clipped.polys().clone(),
            clipped.strips().clone(),
        )?
        .with_point_data(clean_pd)?
        .with_cell_data(clipped.cell_data().clone())?
        .with_field_data(clipped.field_data().clone()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TOL: f64 = 1e-11;

    /// Holds `Sphere::evaluate` and `Cylinder::evaluate` to their exact analytic signed distances.
    #[test]
    fn sphere_and_cylinder_evaluate_exact_signed_distance() {
        let s = Sphere::new([1.5, -2.5, 3.5], 2.0).expect("sphere");
        // dx = 3, dy = 4, dz = 5 => |d| = sqrt(50).
        let got_s = s.evaluate([4.5, 1.5, 8.5]);
        let want_s = 50.0_f64.sqrt() - 2.0;
        assert!((got_s - want_s).abs() < TOL, "sphere: {got_s} vs {want_s}");

        // Tilted non-unit axis [2, 3, 6] (len = 7), non-zero center [1, -2, 3].
        let c = Cylinder::new([1.0, -2.0, 3.0], [2.0, 3.0, 6.0], 1.5).expect("cyl");
        let p = [5.0, 4.0, 11.0];
        let r = [4.0_f64, 6.0, 8.0];
        let ax = [2.0 / 7.0, 3.0 / 7.0, 6.0 / 7.0];
        let proj = r[0] * ax[0] + r[1] * ax[1] + r[2] * ax[2];
        let perp = [r[0] - proj * ax[0], r[1] - proj * ax[1], r[2] - proj * ax[2]];
        let want_c = (perp[0] * perp[0] + perp[1] * perp[1] + perp[2] * perp[2]).sqrt() - 1.5;
        let got_c = c.evaluate(p);
        assert!((got_c - want_c).abs() < TOL, "cyl: {got_c} vs {want_c}");

        // ImplicitClip preserves caller point_data arrays and strips the internal SDF array.
        let mut clip_pd = viskit_core::Attributes::new();
        clip_pd.push(Array::new("keep", 1, DataArray::F64(Arc::from([1.0, 2.0, 3.0]))).expect("k"));
        let poly = PolyData::new(
            viskit_core::Points::new(DataArray::F64(Arc::from([
                0.0, 0.0, 0.0, 4.0, 0.0, 0.0, 4.0, 4.0, 0.0,
            ])))
            .expect("pts"),
            viskit_core::CellArray::empty(),
            viskit_core::CellArray::empty(),
            viskit_core::CellArray::new(Arc::from([0, 3]), Arc::from([0, 1, 2])).expect("p"),
            viskit_core::CellArray::empty(),
        )
        .expect("poly")
        .with_point_data(clip_pd)
        .expect("pd");
        let clipped = ImplicitClip::new(ImplicitFunction::Sphere(s)).execute(&poly).expect("clip");
        assert!(clipped.point_data().get("keep").is_some());
        assert!(clipped.point_data().get(IMPLICIT_TEMP_NAME).is_none());
    }

    /// Holds `ImplicitSlice::offsets` and `ImplicitSlice` over `ImageData` to dimension checks
    /// and non-zero-origin / non-unit-spacing point indexing.
    #[test]
    fn implicit_slice_validates_offsets_and_image_dims_and_samples_world_coords() {
        let sphere = Sphere::new([2.0, 0.5, 6.5], 1.2).expect("sphere");
        let func = ImplicitFunction::Sphere(sphere);
        assert!(matches!(ImplicitSlice::offsets(func, []), Err(Error::NoSliceOffsets)));
        assert!(matches!(ImplicitSlice::offsets(func, [f64::NAN]), Err(Error::NonFiniteOffset(_))));
        let slice = ImplicitSlice::offsets(func, [0.0, 0.25]).expect("offsets");

        for bad_dims in [[1, 3, 3], [3, 1, 3], [3, 3, 1]] {
            let bad = ImageData::new(bad_dims, [0.0; 3], [1.0; 3]).expect("bad");
            assert_eq!(slice.execute(&bad), Err(Error::NotThreeDimensional(bad_dims)));
        }

        // Minimum valid 3D grid [2, 2, 2] succeeds.
        let min_img = ImageData::new([2, 2, 2], [0.0; 3], [1.0; 3]).expect("min");
        assert!(slice.execute(&min_img).is_ok());

        // Asymmetric [3, 4, 5] grid with non-zero origin and non-unit spacing: compare points and
        // polygons bit-for-bit against Contour over the precomputed SDF array.
        let origin = [1.0, -2.0, 3.0];
        let spacing = [0.5, 1.5, 2.0];
        let img = ImageData::new([3, 4, 5], origin, spacing).expect("img");
        let out = ImplicitSlice::new(func).execute(&img).expect("slice");
        assert!(!out.polys().is_empty(), "expected sphere triangles");
        let mut sdf = Vec::with_capacity(60);
        for k in 0..5_u32 {
            for j in 0..4_u32 {
                for i in 0..3_u32 {
                    sdf.push(sphere.evaluate([
                        origin[0] + f64::from(i) * spacing[0],
                        origin[1] + f64::from(j) * spacing[1],
                        origin[2] + f64::from(k) * spacing[2],
                    ]));
                }
            }
        }
        let mut pd = viskit_core::Attributes::new();
        let si = pd.push(Array::new("s", 1, DataArray::F64(Arc::from(sdf))).expect("s"));
        pd.set_active(viskit_core::Attribute::Scalars, si).expect("active");
        let img_sdf = img.with_point_data(pd).expect("pd");
        let expected = crate::Contour::value(ScalarSource::Active(Association::Point), 0.0)
            .expect("contour")
            .execute(&img_sdf)
            .expect("contour exec");
        assert_eq!(out.points(), expected.points());
        assert_eq!(out.polys(), expected.polys());
    }
}
