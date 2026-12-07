//! Integration tests verifying that the `viskit` facade re-exports each enabled layer.

use std::sync::Arc;

use viskit::core::{Array, Attribute, Attributes, DataArray, ImageData};

#[test]
fn facade_reexports_core_and_enabled_layers() {
    let mut point_data = Attributes::new();
    let vals: Vec<f64> = (0..8).map(f64::from).collect();
    let idx = point_data.push(Array::new("s", 1, DataArray::F64(Arc::from(vals))).unwrap());
    point_data.set_active(Attribute::Scalars, idx).unwrap();
    let image =
        ImageData::new([2, 2, 2], [0.0; 3], [1.0; 3]).unwrap().with_point_data(point_data).unwrap();
    assert_eq!(image.n_points(), 8);

    #[cfg(feature = "filters")]
    {
        use viskit::core::Association;
        use viskit::filters::{Filter, ScalarSource, Threshold};
        let filter = Threshold::above(ScalarSource::Active(Association::Point), 0.0).unwrap();
        let grid = filter.execute(&image).unwrap();
        assert_eq!(grid.n_cells(), 1);

        #[cfg(feature = "io")]
        {
            use viskit::io::{ReadOptions, WriteOptions, read_vtu, write_vtu};
            let mut bytes = Vec::new();
            write_vtu(&grid, &WriteOptions::default(), &mut bytes).unwrap();
            let decoded = read_vtu(bytes.as_slice(), &ReadOptions::new(1 << 20)).unwrap();
            assert_eq!(decoded, grid);
        }
    }

    #[cfg(all(feature = "pipeline", feature = "filters"))]
    {
        use viskit::core::Association;
        use viskit::filters::{ScalarSource, Threshold};
        use viskit::pipeline::{Pipeline, Request};
        let mut pipe = Pipeline::new();
        let src = pipe.add_source(image);
        let filter = Threshold::above(ScalarSource::Active(Association::Point), 0.0).unwrap();
        let out = pipe.add_filter(src, filter).unwrap();
        let grid = pipe.update(out, &Request::new()).unwrap();
        assert_eq!(grid.n_cells(), 1);
    }

    #[cfg(feature = "render")]
    {
        let cam = viskit::render::Camera::parallel([0.0; 3], [0.0, 0.0, 5.0], [0.0, 1.0, 0.0], 1.0);
        assert!(cam.is_ok());
    }

    #[cfg(feature = "brodo")]
    {
        let _err_ty = std::any::TypeId::of::<viskit::brodo::Error>();
    }
}
