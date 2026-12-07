//! `Contour`: Marching Cubes triangle isosurface extraction from 3D `ImageData`.

use viskit_core::{Association, ImageData, PolyData, UnstructuredGrid};

use crate::gather::{resolve_scalar, scalar_as_f64};
use crate::grid::IndexedCell;
use crate::marching_cubes::extract_image_surfaces;
use crate::slice_mesh::{ContourMeshInput, contour_indexed_cells};
use crate::{Error, Filter, ScalarSource};

/// Extracts triangle isosurfaces from a 3D [`ImageData`] by Marching Cubes (ADR-0030).
///
/// Requires a single-component `Point` scalar array selected via [`ScalarSource`], skips
/// voxels containing any `NaN` corner, deduplicates shared edge and corner intersections
/// topologically, removes degenerate triangles and orphan vertices, interpolates all
/// `point_data` arrays, copies `cell_data` from source voxels, and shares `field_data`.
#[derive(Debug, Clone, PartialEq)]
pub struct Contour {
    source: ScalarSource,
    values: Vec<f64>,
}

impl Contour {
    /// Extracts a single isosurface at `value`.
    ///
    /// # Errors
    ///
    /// [`Error::UnsupportedAssociation`] if `source` selects cell data, and
    /// [`Error::NonFiniteIso`] if `value` is `NaN` or infinite.
    pub fn value(source: ScalarSource, value: f64) -> Result<Self, Error> {
        Self::values(source, [value])
    }

    /// Extracts one isosurface per value in `values`, concatenating triangles in caller order.
    ///
    /// # Errors
    ///
    /// [`Error::UnsupportedAssociation`] if `source` selects cell data,
    /// [`Error::NoIsoValues`] if `values` is empty, and [`Error::NonFiniteIso`] at the
    /// first non-finite value.
    pub fn values(
        source: ScalarSource,
        values: impl IntoIterator<Item = f64>,
    ) -> Result<Self, Error> {
        let association = match &source {
            ScalarSource::Active(assoc) | ScalarSource::Named(assoc, _) => *assoc,
        };
        if matches!(association, Association::Cell) {
            return Err(Error::UnsupportedAssociation { filter: "Contour", association });
        }
        let collected: Vec<f64> = values.into_iter().collect();
        if collected.is_empty() {
            return Err(Error::NoIsoValues);
        }
        for &iso in &collected {
            if !iso.is_finite() {
                return Err(Error::NonFiniteIso(iso));
            }
        }
        Ok(Self { source, values: collected })
    }
}

impl Filter<ImageData> for Contour {
    type Output = PolyData;

    fn execute(&self, input: &ImageData) -> Result<PolyData, Error> {
        contour_image(input, &self.source, &self.values)
    }
}

impl Filter<UnstructuredGrid> for Contour {
    type Output = PolyData;

    fn execute(&self, input: &UnstructuredGrid) -> Result<PolyData, Error> {
        let (_assoc, scalars) =
            resolve_scalar(input.point_data(), input.cell_data(), &self.source)?;
        let values: Vec<f64> = (0..input.n_points()).map(|pt| scalar_as_f64(scalars, pt)).collect();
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
            offsets: &self.values,
        })
    }
}

fn contour_image(
    image: &ImageData,
    source: &ScalarSource,
    values: &[f64],
) -> Result<PolyData, Error> {
    let dims = image.dimensions();
    if dims[0] < 2 || dims[1] < 2 || dims[2] < 2 {
        return Err(Error::NotThreeDimensional(dims));
    }
    let (_assoc, scalars) = resolve_scalar(image.point_data(), image.cell_data(), source)?;
    extract_image_surfaces(image, values, |pt| scalar_as_f64(scalars, pt))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn constructor_rejects_cell_association_empty_and_non_finite_values() {
        let cell_src = ScalarSource::Active(Association::Cell);
        assert_eq!(
            Contour::value(cell_src.clone(), 0.0),
            Err(Error::UnsupportedAssociation {
                filter: "Contour",
                association: Association::Cell,
            })
        );
        assert_eq!(
            Contour::values(cell_src, [0.0, 1.0]),
            Err(Error::UnsupportedAssociation {
                filter: "Contour",
                association: Association::Cell,
            })
        );

        let pt_src = ScalarSource::Active(Association::Point);
        assert_eq!(Contour::values(pt_src.clone(), []), Err(Error::NoIsoValues));
        for bad in [f64::INFINITY, f64::NEG_INFINITY] {
            assert_eq!(Contour::value(pt_src.clone(), bad), Err(Error::NonFiniteIso(bad)));
            assert_eq!(Contour::values(pt_src.clone(), [0.0, bad]), Err(Error::NonFiniteIso(bad)));
        }
        assert!(
            matches!(Contour::value(pt_src.clone(), f64::NAN), Err(Error::NonFiniteIso(x)) if x.is_nan())
        );
        assert!(matches!(
            Contour::values(pt_src, [0.0, f64::NAN]),
            Err(Error::NonFiniteIso(x)) if x.is_nan()
        ));
    }

    #[test]
    fn non_three_dimensional_images_are_refused() {
        let contour = Contour::value(ScalarSource::Active(Association::Point), 0.0).expect("ok");
        for dims in [[4, 3, 1], [4, 1, 3], [1, 4, 3], [4, 1, 1], [1, 1, 1], [0, 3, 2]] {
            let img = ImageData::new(dims, [0.0; 3], [1.0; 3]).expect("img");
            assert_eq!(contour.execute(&img), Err(Error::NotThreeDimensional(dims)));
        }
    }
}
