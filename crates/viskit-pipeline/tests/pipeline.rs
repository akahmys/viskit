//! Integration, caching, parallelism and determinism tests for `viskit-pipeline` (ADR-0035).

use std::sync::{Arc, Barrier};

use rayon::ThreadPoolBuilder;
use viskit_core::{
    Array, Association, Attribute, Attributes, CellArray, DataArray, DataObject, ImageData,
    MultiBlock, Points, PolyData, SparseVolume, Tile, UnstructuredGrid,
};
use viskit_filters::{
    Clip, Contour, Filter, Glyph, Plane, ScalarSource, Slice, SparseToBlocks, Threshold,
};
use viskit_pipeline::{Dataset, Error, Pipeline, Request};

fn scalar_image(hi: f64) -> ImageData {
    let mut pd = Attributes::new();
    let vals = [0.0, hi, 0.0, hi, 0.0, hi, 0.0, hi];
    let idx = pd.push(Array::new("f", 1, DataArray::F64(Arc::from(vals))).expect("a"));
    pd.set_active(Attribute::Scalars, idx).expect("s");
    ImageData::new([2, 2, 2], [0.0; 3], [1.0; 3]).expect("i").with_point_data(pd).expect("pd")
}

fn unit_poly() -> PolyData {
    PolyData::new(
        Points::new(DataArray::F64(Arc::from([0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0])))
            .expect("p"),
        CellArray::empty(),
        CellArray::empty(),
        CellArray::new(Arc::from([0, 3]), Arc::from([0, 1, 2])).expect("c"),
        CellArray::empty(),
    )
    .expect("pd")
}

#[test]
fn dataset_trait_round_trips_all_kinds_and_rejects_mismatches() {
    let img = DataObject::Image(scalar_image(1.0));
    let pd = DataObject::Poly(unit_poly());
    let ug = DataObject::Unstructured(
        UnstructuredGrid::new(
            Points::new(DataArray::F64(Arc::from([]))).expect("p"),
            CellArray::empty(),
            Arc::from([]),
        )
        .expect("u"),
    );
    let sv = DataObject::Sparse(
        SparseVolume::new(
            0.0,
            Vec::new(),
            Arc::from([]),
            vec![Tile::new([0; 3], 8, 1.0).expect("t")],
        )
        .expect("s"),
    );
    let mb = DataObject::Multi(MultiBlock::new());

    assert!(ImageData::from_object(&img).is_some() && ImageData::from_object(&pd).is_none());
    assert!(PolyData::from_object(&pd).is_some() && PolyData::from_object(&img).is_none());
    assert!(
        UnstructuredGrid::from_object(&ug).is_some()
            && UnstructuredGrid::from_object(&mb).is_none()
    );
    assert!(SparseVolume::from_object(&sv).is_some() && SparseVolume::from_object(&ug).is_none());
    assert!(MultiBlock::from_object(&mb).is_some() && MultiBlock::from_object(&sv).is_none());
    assert!(DataObject::from_object(&img).is_some());
}

#[test]
fn all_six_filters_compose_in_typed_pipeline() {
    let mut pipe = Pipeline::new();
    let img = pipe.add_source(scalar_image(2.0));
    let iso = pipe
        .add_filter(img, Contour::value(ScalarSource::Active(Association::Point), 1.0).expect("c"))
        .expect("iso");
    let gly = pipe.add_filter(iso, Glyph::new(unit_poly())).expect("gly");
    let thr = pipe
        .add_filter(
            img,
            Threshold::above(ScalarSource::Active(Association::Point), 0.0).expect("t"),
        )
        .expect("thr");
    let plane = Plane::from_origin_normal([0.5; 3], [1.0, 0.0, 0.0]).expect("p");
    let clp = pipe.add_filter(thr, Clip::plane(plane)).expect("clp");
    let cut = pipe.add_filter(img, Slice::plane(plane)).expect("cut");
    let sv = pipe.add_source(
        SparseVolume::new(
            0.0,
            Vec::new(),
            Arc::from([]),
            vec![Tile::new([0; 3], 8, 3.0).expect("t")],
        )
        .expect("sv"),
    );
    let blk = pipe.add_filter(sv, SparseToBlocks::new("v")).expect("blk");
    let all = pipe
        .add_multiblock(&[
            ("gly", gly.id()),
            ("clp", clp.id()),
            ("cut", cut.id()),
            ("blk", blk.id()),
        ])
        .expect("all");

    let out = pipe.update(all, &Request::new()).expect("ok");
    assert_eq!(out.len(), 4);
    assert_eq!(out.blocks()[0].name(), "gly");
    assert_eq!(out.blocks()[3].name(), "blk");
    let obj = pipe.update_object(cut.id(), &Request::new()).expect("obj");
    assert!(matches!(*obj, DataObject::Poly(_)));
}

#[test]
fn caching_skips_clean_branches_and_recomputes_only_stale_subgraph() {
    let mut pipe = Pipeline::new();
    let src_a = pipe.add_source(scalar_image(2.0));
    let src_b = pipe.add_source(scalar_image(4.0));
    let p1 = Plane::from_origin_normal([0.5; 3], [1.0, 0.0, 0.0]).expect("p1");
    let p2 = Plane::from_origin_normal([0.5; 3], [0.0, 1.0, 0.0]).expect("p2");
    let fa = pipe.add_filter(src_a, Slice::plane(p1)).expect("fa");
    let fa2 = pipe.add_filter(fa, Slice::plane(p2)).expect("fa2");
    let fb = pipe.add_filter(src_b, Slice::plane(p1)).expect("fb");
    let mb = pipe.add_multiblock(&[("a", fa2.id()), ("b", fb.id())]).expect("mb");
    let req = Request::new();
    let counts = |p: &Pipeline| {
        [src_a.id(), fa.id(), fa2.id(), fb.id(), mb.id()].map(|id| p.executions(id).expect("e"))
    };

    let _ = pipe.update(mb, &req).expect("1");
    assert_eq!(counts(&pipe), [0, 1, 1, 1, 1]);
    let _ = pipe.update(mb, &req).expect("2");
    assert_eq!(counts(&pipe), [0, 1, 1, 1, 1]);

    pipe.set_filter::<PolyData, _, _>(fa2, Slice::plane(p1)).expect("sf");
    assert_eq!(pipe.revision(fa2.id()).expect("r"), 2);
    let _ = pipe.update(mb, &req).expect("3");
    assert_eq!(counts(&pipe), [0, 1, 2, 1, 2]);

    pipe.set_source(src_a, scalar_image(6.0)).expect("ss");
    assert_eq!(pipe.revision(src_a.id()).expect("r"), 2);
    let _ = pipe.update(mb, &req).expect("4");
    assert_eq!(counts(&pipe), [0, 2, 3, 1, 3]);

    pipe.invalidate(src_b.id()).expect("inv_s");
    assert_eq!(pipe.revision(src_b.id()).expect("r"), 2);
    let _ = pipe.update(mb, &req).expect("5");
    assert_eq!(counts(&pipe), [0, 2, 3, 2, 4]);
    pipe.invalidate(fb.id()).expect("inv_f");
    assert_eq!(pipe.revision(fb.id()).expect("r"), 2);
    let _ = pipe.update(fb, &req).expect("6");
    assert_eq!(pipe.executions(fb.id()).expect("b"), 3);
}

#[test]
fn rewiring_diamond_graphs_and_multihop_cycles() {
    let mut pipe = Pipeline::new();
    let s1 = pipe.add_source(scalar_image(2.0));
    let s2 = pipe.add_source(scalar_image(8.0));
    let p = Plane::from_origin_normal([0.5; 3], [1.0, 0.0, 0.0]).expect("p");
    let a = pipe.add_filter(s1, Slice::plane(p)).expect("a");
    let b = pipe.add_filter(a, Slice::plane(p)).expect("b");
    let c = pipe.add_filter(b, Slice::plane(p)).expect("c");

    assert_eq!(pipe.set_input(b, c), Err(Error::CycleDetected(b.id())));
    assert_eq!(
        pipe.set_input(b, s1),
        Err(Error::TypeMismatch { node: b.id(), expected: "PolyData", found: "ImageData" })
    );
    pipe.set_input(a, s2).expect("rewire");
    assert_eq!(pipe.revision(a.id()).expect("r"), 2);
    let _ = pipe.update(c, &Request::new()).expect("ok");
    assert_eq!(pipe.executions(a.id()).expect("a"), 1);

    let dead = pipe.add_source(scalar_image(1.0));
    pipe.remove(dead.id()).expect("rm");
    assert_eq!(pipe.add_filter(dead, Slice::plane(p)), Err(Error::MissingNode(dead.id())));
    assert_eq!(pipe.add_multiblock(&[("x", dead.id())]), Err(Error::MissingNode(dead.id())));
    assert_eq!(pipe.set_input(a, dead), Err(Error::MissingNode(dead.id())));
    assert_eq!(pipe.invalidate(dead.id()), Err(Error::MissingNode(dead.id())));
    assert_eq!(pipe.revision(dead.id()), Err(Error::MissingNode(dead.id())));
    assert_eq!(pipe.executions(dead.id()), Err(Error::MissingNode(dead.id())));
}

struct BarrierFilter(Arc<Barrier>);

impl Filter<ImageData> for BarrierFilter {
    type Output = ImageData;

    fn execute(&self, input: &ImageData) -> Result<ImageData, viskit_filters::Error> {
        let _ = self.0.wait();
        Ok(input.clone())
    }
}

#[test]
fn independent_branches_run_in_parallel_and_stay_deterministic() {
    let mut par_pipe = Pipeline::new();
    let src = par_pipe.add_source(scalar_image(2.0));
    let barrier = Arc::new(Barrier::new(2));
    let b1 = par_pipe.add_filter(src, BarrierFilter(Arc::clone(&barrier))).expect("b1");
    let b2 = par_pipe.add_filter(src, BarrierFilter(barrier)).expect("b2");
    ThreadPoolBuilder::new().num_threads(2).build().expect("pool").install(|| {
        let outs = par_pipe.update_all(&[b1.id(), b2.id()], &Request::new()).expect("par");
        assert_eq!(outs.len(), 2);
    });

    let run = |threads| {
        ThreadPoolBuilder::new().num_threads(threads).build().expect("p").install(|| {
            let mut pipe = Pipeline::new();
            let s = pipe.add_source(scalar_image(3.0));
            let mut entries = Vec::new();
            for i in 0..8_u8 {
                let iso = 0.25 * f64::from(i + 1);
                let n = pipe
                    .add_filter(
                        s,
                        Contour::value(ScalarSource::Active(Association::Point), iso).expect("c"),
                    )
                    .expect("n");
                entries.push((format!("b{i}"), n.id()));
            }
            let refs: Vec<(&str, _)> = entries.iter().map(|(k, v)| (k.as_str(), *v)).collect();
            let mb = pipe.add_multiblock(&refs).expect("mb");
            pipe.update(mb, &Request::new()).expect("ok").clone()
        })
    };
    assert_eq!(run(1), run(4));
}

#[test]
fn filter_errors_propagate_without_corrupting_cache() {
    let mut pipe = Pipeline::new();
    let bare = ImageData::new([2, 2, 2], [0.0; 3], [1.0; 3]).expect("i");
    let src = pipe.add_source(bare);
    let iso = pipe
        .add_filter(src, Contour::value(ScalarSource::Active(Association::Point), 0.5).expect("c"))
        .expect("iso");
    assert!(matches!(
        pipe.update(iso, &Request::new()),
        Err(Error::Filter(viskit_filters::Error::MissingActiveScalars(Association::Point)))
    ));
    assert_eq!(pipe.executions(iso.id()).expect("e"), 0);
    pipe.set_source(src, scalar_image(2.0)).expect("fix");
    let poly = pipe.update(iso, &Request::new()).expect("ok");
    assert!(poly.n_cells() > 0);
    assert_eq!(pipe.executions(iso.id()).expect("e"), 1);
}
