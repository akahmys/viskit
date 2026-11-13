//! The Image tier's computed check (TESTING.md §1, ADR-0022): what is drawn at each pixel
//! centre, against the triangles' coverage, colour and nearer depth there computed in f64.

mod png;

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;

use viskit_core::{CellArray, DataArray, Points, PolyData};
use viskit_render::{Actor, Camera, Error, Image, Renderer, Scene};

type Triangle = [[f64; 3]; 3];

/// One actor's triangles and colour, and whether its points are F32.
struct Part {
    triangles: Vec<Triangle>,
    colour: [u8; 3],
    f32: bool,
}

/// A camera as given to `Camera::parallel`.
#[derive(Clone, Copy)]
struct View {
    focal: [f64; 3],
    position: [f64; 3],
    up: [f64; 3],
    scale: f64,
}

/// A small deterministic generator (SplitMix64), so every run draws the same scenes.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^= z >> 31;
        (z >> 11) as f64 / (1_u64 << 53) as f64
    }

    /// A point within `half` of `centre` on each axis.
    fn point(&mut self, centre: [f64; 3], half: f64) -> [f64; 3] {
        centre.map(|c| c + (2.0 * self.next() - 1.0) * half)
    }

    /// A triangle about a point within `half` of `centre`, of a size up to `size`.
    fn triangle(&mut self, centre: [f64; 3], half: f64, size: f64) -> Triangle {
        let at = self.point(centre, half);
        let s = size * (0.1 + 0.9 * self.next());
        [self.point(at, s), self.point(at, s), self.point(at, s)]
    }
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "an F32 actor's points are its f64 corners rounded"
)]
fn poly(part: &Part) -> PolyData {
    let corners = part.triangles.iter().flatten().flatten().copied();
    let data = if part.f32 {
        DataArray::F32(corners.map(|c| c as f32).collect())
    } else {
        DataArray::F64(corners.collect())
    };
    let n = i64::try_from(part.triangles.len()).unwrap();
    let offsets: Arc<[i64]> = (0..=n).map(|i| 3 * i).collect();
    let polys = CellArray::new(offsets, (0..3 * n).collect()).unwrap();
    let none = CellArray::empty;
    PolyData::new(Points::new(data).unwrap(), none(), none(), polys, none()).unwrap()
}

fn draw(view: View, background: [u8; 3], parts: &[Part], width: u32, height: u32) -> Image {
    let camera = Camera::parallel(view.focal, view.position, view.up, view.scale).unwrap();
    let mut scene = Scene::new(camera, background);
    for part in parts {
        scene.add(Actor::new(&poly(part), part.colour).unwrap());
    }
    Renderer::headless().unwrap().draw(&scene, width, height).unwrap()
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn unit(v: [f64; 3]) -> [f64; 3] {
    let l = dot(v, v).sqrt();
    v.map(|c| c / l)
}

/// A corner in pixels, `x` from the left and `y` from the top, and its distance along the
/// direction of projection.
fn to_pixels(view: View, p: [f64; 3], width: f64, height: f64) -> [f64; 3] {
    let forward = unit(sub(view.focal, view.position));
    let right = unit(cross(forward, view.up));
    let up = cross(right, forward);
    let d = sub(p, view.focal);
    let x = dot(d, right) / (view.scale * width / height);
    let y = dot(d, up) / view.scale;
    [(x + 1.0) / 2.0 * width, (1.0 - y) / 2.0 * height, dot(sub(p, view.position), forward)]
}

/// What a pixel centre shows, computed in f64.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Expected {
    /// The colour of the nearest triangle covering the centre, or the background.
    Colour([u8; 3]),
    /// A centre within 1/256 px of a covering triangle's edge, or where the nearest two
    /// are as near as rounding to f32 can tell: either colour may be drawn.
    Open,
}

/// The expected value of every pixel centre, in rows from the top.
fn expected(
    view: View,
    background: [u8; 3],
    parts: &[Part],
    width: u32,
    height: u32,
) -> Vec<Expected> {
    let (w, h) = (f64::from(width), f64::from(height));
    let screen: Vec<([[f64; 3]; 3], [u8; 3])> = parts
        .iter()
        .flat_map(|part| {
            part.triangles.iter().map(|t| (t.map(|p| to_pixels(view, p, w, h)), part.colour))
        })
        .collect();
    let depths = screen.iter().flat_map(|(t, _)| t.iter().map(|p| p[2]));
    let span =
        depths.clone().fold(f64::NEG_INFINITY, f64::max) - depths.fold(f64::INFINITY, f64::min);
    let mut out = Vec::new();
    for y in 0..height {
        for x in 0..width {
            let centre = [f64::from(x) + 0.5, f64::from(y) + 0.5];
            out.push(at(centre, &screen, background, span));
        }
    }
    out
}

fn at(
    centre: [f64; 2],
    screen: &[([[f64; 3]; 3], [u8; 3])],
    background: [u8; 3],
    span: f64,
) -> Expected {
    let mut hits: Vec<(f64, [u8; 3])> = Vec::new();
    for (t, colour) in screen {
        let edge = |a: [f64; 3], b: [f64; 3]| {
            let value = (b[0] - a[0]) * (centre[1] - a[1]) - (b[1] - a[1]) * (centre[0] - a[0]);
            (value, value / (b[0] - a[0]).hypot(b[1] - a[1]))
        };
        let edges = [edge(t[1], t[2]), edge(t[2], t[0]), edge(t[0], t[1])];
        let area: f64 = edges.iter().map(|e| e.0).sum();
        if area.abs() < 1e-9 {
            continue; // a triangle seen edge on covers no centre
        }
        let inside = edges.iter().all(|e| e.0 * area.signum() >= 0.0);
        let near_edge = edges.iter().any(|e| e.1.abs() < 1.0 / 256.0);
        if near_edge && edges.iter().all(|e| e.0 * area.signum() >= 0.0 || e.1.abs() < 1.0 / 256.0)
        {
            return Expected::Open;
        }
        if inside {
            let depth = (0..3).map(|i| edges[i].0 / area * t[i][2]).sum();
            hits.push((depth, *colour));
        }
    }
    hits.sort_by(|a, b| a.0.total_cmp(&b.0));
    match hits.as_slice() {
        [] => Expected::Colour(background),
        [only] => Expected::Colour(only.1),
        [first, second, ..] if second.0 - first.0 < 1e-5 * span && first.1 != second.1 => {
            Expected::Open
        }
        [first, ..] => Expected::Colour(first.1),
    }
}

/// Holds `image` to `expected`: every decided centre within one in each channel, opaque.
/// Returns how many centres were decided and how many of those a triangle covers.
fn check(image: &Image, expected: &[Expected], background: [u8; 3]) -> (usize, usize) {
    let (mut decided, mut covered, mut wrong) = (0, 0, Vec::new());
    for (i, e) in expected.iter().enumerate() {
        let Expected::Colour(colour) = *e else { continue };
        decided += 1;
        covered += usize::from(colour != background);
        let got = &image.pixels()[4 * i..4 * i + 4];
        let close = (0..3).all(|c| got[c].abs_diff(colour[c]) <= 1) && got[3] == 255;
        if !close {
            wrong.push((
                i % image.width() as usize,
                i / image.width() as usize,
                got.to_vec(),
                colour,
            ));
        }
    }
    assert!(
        wrong.is_empty(),
        "{} pixels differ, the first: {:?}",
        wrong.len(),
        &wrong[..wrong.len().min(5)]
    );
    (decided, covered)
}

/// Three actors of random triangles about `centre`, one with F32 points.
fn parts(seed: u64, centre: [f64; 3], half: f64) -> Vec<Part> {
    let mut rng = Rng(seed);
    [[230, 40, 40], [40, 200, 60], [50, 80, 240]]
        .into_iter()
        .enumerate()
        .map(|(i, colour)| Part {
            triangles: (0..25).map(|_| rng.triangle(centre, half, half)).collect(),
            colour,
            f32: i == 0,
        })
        .collect()
}

#[test]
fn random_triangles_are_drawn_as_computed_at_pixel_centres() {
    let background = [10, 20, 30];
    // The third camera stands among the triangles: those behind it are drawn too.
    let positions = [[6.0, 4.0, 9.0], [-7.0, 3.0, -8.0], [1.0, 0.5, 1.5]];
    for (seed, position) in [1, 2, 3].into_iter().zip(positions) {
        let parts = parts(seed, [0.0; 3], 4.0);
        let view = View { focal: [0.5, -0.25, 0.0], position, up: [0.1, 1.0, 0.2], scale: 5.0 };
        // A width whose rows are not a multiple of 256 bytes, so the padding is removed.
        let (width, height) = (150, 110);
        let image = draw(view, background, &parts, width, height);
        assert_eq!(
            (image.width(), image.height(), image.pixels().len()),
            (width, height, 4 * 150 * 110)
        );
        let expected = expected(view, background, &parts, width, height);
        let (decided, covered) = check(&image, &expected, background);
        for (y, row) in image.pixels().as_chunks::<{ 4 * 150 }>().0.iter().enumerate().rev() {
            for (x, pixel) in row.as_chunks::<4>().0.iter().enumerate() {
                let at = (u32::try_from(x).unwrap(), u32::try_from(y).unwrap());
                assert_eq!(image.pixel(at.0, at.1), Some(*pixel), "{at:?}");
            }
        }
        assert!(
            decided > expected.len() * 9 / 10,
            "{decided} of {} centres decided",
            expected.len()
        );
        assert!(
            covered > decided / 4 && covered < decided * 9 / 10,
            "{covered} of {decided} covered"
        );
    }
}

#[test]
fn points_far_from_the_origin_are_drawn_as_computed() {
    // At 1e8, f32 holds only every 8th unit: a scene of 8 units survives only if it is
    // carried to the camera in f64.
    let far = [1.0e8, -3.0e8, 2.0e8];
    let parts: Vec<Part> =
        parts(7, far, 4.0).into_iter().map(|p| Part { f32: false, ..p }).collect();
    let position = [far[0] + 6.0, far[1] + 4.0, far[2] + 9.0];
    let view = View { focal: far, position, up: [0.0, 1.0, 0.0], scale: 5.0 };
    let image = draw(view, [0, 0, 0], &parts, 128, 128);
    let expected = expected(view, [0, 0, 0], &parts, 128, 128);
    let (decided, covered) = check(&image, &expected, [0, 0, 0]);
    assert!(covered > decided / 4, "{covered} of {decided} covered");
}

#[test]
fn a_scene_drawn_again_gives_the_same_bytes() {
    let view =
        View { focal: [0.0; 3], position: [1.0, 2.0, 10.0], up: [0.0, 1.0, 0.0], scale: 5.0 };
    let parts = parts(11, [0.0; 3], 4.0);
    let first = draw(view, [0, 0, 0], &parts, 96, 64);
    for _ in 0..3 {
        assert_eq!(draw(view, [0, 0, 0], &parts, 96, 64), first);
    }
}

#[test]
fn a_scene_of_no_actors_is_its_background() {
    let camera = Camera::parallel([0.0; 3], [0.0, 0.0, 1.0], [0.0, 1.0, 0.0], 1.0).unwrap();
    let image = Renderer::headless().unwrap().draw(&Scene::new(camera, [1, 2, 3]), 3, 2).unwrap();
    assert_eq!(image.pixels(), [1, 2, 3, 255].repeat(6));
    assert_eq!(
        (image.pixel(2, 1), image.pixel(3, 0), image.pixel(0, 2)),
        (Some([1, 2, 3, 255]), None, None)
    );
}

fn cells(counts: &[i64]) -> CellArray {
    let offsets: Arc<[i64]> = std::iter::once(0)
        .chain(counts.iter().scan(0, |s, c| {
            *s += c;
            Some(*s)
        }))
        .collect();
    let total = *offsets.last().unwrap();
    CellArray::new(offsets, (0..total).map(|i| i % 4).collect()).unwrap()
}

#[test]
fn kinds_other_than_triangles_are_refused_by_name() {
    let points = || Points::new(DataArray::F64(Arc::from([0.0; 12]))).unwrap();
    let none = CellArray::empty;
    let refused = |verts, lines, polys, strips| {
        Actor::new(&PolyData::new(points(), verts, lines, polys, strips).unwrap(), [0; 3])
            .unwrap_err()
    };
    assert_eq!(refused(cells(&[1]), none(), cells(&[3]), none()), Error::Vertices);
    assert_eq!(refused(none(), cells(&[2]), cells(&[3]), none()), Error::Lines);
    assert_eq!(refused(none(), none(), cells(&[3]), cells(&[4])), Error::Strips);
    assert_eq!(
        refused(none(), none(), cells(&[3, 3, 4]), none()),
        Error::Polygon { index: 2, points: 4 }
    );
    assert_eq!(
        refused(none(), none(), cells(&[3, 2]), none()),
        Error::Polygon { index: 1, points: 2 }
    );
}

#[test]
fn a_triangle_s_point_not_finite_is_refused() {
    let mut values = [0.0; 12];
    values[10] = f64::NAN; // point 3, which the second triangle names
    let points = Points::new(DataArray::F64(Arc::from(values))).unwrap();
    let none = CellArray::empty;
    let polys = CellArray::new(Arc::from([0, 3, 6]), Arc::from([0, 1, 2, 1, 2, 3])).unwrap();
    let poly = PolyData::new(points, none(), none(), polys, none()).unwrap();
    assert_eq!(Actor::new(&poly, [0; 3]), Err(Error::PointNotFinite(3)));
}

#[test]
fn a_camera_without_a_projection_is_refused() {
    let (o, z, y) = ([0.0; 3], [0.0, 0.0, 1.0], [0.0, 1.0, 0.0]);
    assert_eq!(Camera::parallel(o, z, y, 0.0), Err(Error::ParallelScale(0.0)));
    assert_eq!(Camera::parallel(o, z, y, -1.0), Err(Error::ParallelScale(-1.0)));
    assert_eq!(Camera::parallel(o, z, y, f64::INFINITY), Err(Error::CameraNotFinite));
    assert_eq!(Camera::parallel([f64::NAN, 0.0, 0.0], z, y, 1.0), Err(Error::CameraNotFinite));
    assert_eq!(Camera::parallel(o, [0.0, 0.0, f64::NAN], y, 1.0), Err(Error::CameraNotFinite));
    assert_eq!(Camera::parallel(o, z, [0.0, f64::NAN, 0.0], 1.0), Err(Error::CameraNotFinite));
    assert_eq!(Camera::parallel(z, z, y, 1.0), Err(Error::NoDirection));
    assert_eq!(Camera::parallel(o, [0.0, 0.0, 1e150], y, 1.0).map(|_| ()), Ok(()));
    assert_eq!(Camera::parallel([-1e300; 3], [1e300; 3], y, 1.0), Err(Error::NoDirection));
    assert_eq!(Camera::parallel(o, z, [0.0, 0.0, -2.0], 1.0), Err(Error::ViewUp));
    assert_eq!(Camera::parallel(o, z, o, 1.0), Err(Error::ViewUp));
}

#[test]
fn a_size_of_zero_or_over_the_device_s_is_refused() {
    let camera = Camera::parallel([0.0; 3], [0.0, 0.0, 1.0], [0.0, 1.0, 0.0], 1.0).unwrap();
    let scene = Scene::new(camera, [0; 3]);
    let renderer = Renderer::headless().unwrap();
    let max = match renderer.draw(&scene, 0, 1) {
        Err(Error::Size { width: 0, height: 1, max }) => max,
        other => panic!("{other:?}"),
    };
    assert!(max >= 2048, "{max}");
    assert!(matches!(renderer.draw(&scene, 1, 0), Err(Error::Size { width: 1, height: 0, .. })));
    assert!(matches!(renderer.draw(&scene, max + 1, 1), Err(Error::Size { .. })));
    assert!(matches!(renderer.draw(&scene, 1, max + 1), Err(Error::Size { .. })));
    assert_eq!(renderer.draw(&scene, max, 1).map(|i| i.width()), Ok(max));
    assert_eq!(renderer.draw(&scene, 1, max).map(|i| i.height()), Ok(max));
}

/// The scenes held to golden images (ADR-0024): the computed check's, by name.
fn golden_scenes() -> Vec<(&'static str, View, [u8; 3], Vec<Part>)> {
    let positions = [[6.0, 4.0, 9.0], [-7.0, 3.0, -8.0], [1.0, 0.5, 1.5]];
    let mut scenes: Vec<_> = ["seeded-1", "seeded-2", "seeded-3"]
        .into_iter()
        .zip(positions)
        .zip(1..)
        .map(|((name, position), seed)| {
            let view = View { focal: [0.5, -0.25, 0.0], position, up: [0.1, 1.0, 0.2], scale: 5.0 };
            (name, view, [10, 20, 30], parts(seed, [0.0; 3], 4.0))
        })
        .collect();
    let far = [1.0e8, -3.0e8, 2.0e8];
    let position = [far[0] + 6.0, far[1] + 4.0, far[2] + 9.0];
    let view = View { focal: far, position, up: [0.0, 1.0, 0.0], scale: 5.0 };
    let parts = parts(7, far, 4.0).into_iter().map(|p| Part { f32: false, ..p }).collect();
    scenes.push(("far", view, [0, 0, 0], parts));
    scenes.push(("empty", view, [200, 100, 50], Vec::new()));
    scenes
}

/// Each scene is drawn as its golden image, as decoded pixels: every channel within 1, and
/// at most 0.5% of the pixels beyond that, those an edge's coverage can move (ADR-0024).
/// `VISKIT_BLESS_IMAGES=1` writes the golden images instead, to be looked at (T8).
#[test]
fn scenes_are_drawn_as_their_golden_images() {
    let data = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data");
    let bless = std::env::var("VISKIT_BLESS_IMAGES").is_ok_and(|v| v == "1");
    let mut failures = Vec::new();
    for (name, view, background, parts) in golden_scenes() {
        let image = draw(view, background, &parts, 256, 256);
        let path = data.join(format!("{name}.png"));
        if bless {
            std::fs::create_dir_all(&data).unwrap();
            png::write(&path, image.width(), image.height(), image.pixels());
        }
        let (width, height, golden) = png::read(&path);
        assert_eq!((width, height), (image.width(), image.height()), "{name}");
        let pixels = image.pixels().as_chunks::<4>().0.iter().zip(golden.as_chunks::<4>().0);
        let off: Vec<usize> = pixels
            .enumerate()
            .filter(|(_, (a, b))| a.iter().zip(*b).any(|(a, b)| a.abs_diff(*b) > 1))
            .map(|(i, _)| i)
            .collect();
        if off.len() * 200 > golden.len() / 4 {
            let drawn = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("{name}.png"));
            png::write(&drawn, image.width(), image.height(), image.pixels());
            let first: Vec<_> = off.iter().take(5).map(|i| (i % 256, i / 256)).collect();
            failures.push(format!(
                "{name}: {} pixels off, first {first:?}, drawn {}",
                off.len(),
                drawn.display()
            ));
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}

fn golden_paths() -> Vec<PathBuf> {
    let data = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data");
    golden_scenes().iter().map(|(name, ..)| data.join(format!("{name}.png"))).collect()
}

#[test]
fn the_png_crc_is_the_specification_s() {
    // Python's zlib.crc32, the same CRC, gives these (run on 2026-11-13).
    assert_eq!(png::crc32(b"IEND"), 0xAE42_6082);
    assert_eq!(png::crc32(b"123456789"), 0xCBF4_3926);
}

#[test]
fn a_png_is_read_back_as_written_and_a_wrong_crc_refused() {
    let pixels: Vec<u8> = (0..5 * 3 * 4).map(|i| u8::try_from(i * 7 % 256).unwrap()).collect();
    let mut bytes = png::encode(5, 3, &pixels);
    assert_eq!(png::decode(&bytes), Ok((5, 3, pixels)));
    let last = bytes.len() - 13; // the IDAT's last byte, before its CRC and IEND
    bytes[last] ^= 1;
    assert_eq!(png::decode(&bytes), Err("the CRC of \"IDAT\" is wrong".to_owned()));
}

/// VTK's PNG reader reads each golden image to the pixels the test's reader gives
/// (ADR-0024, TESTING.md T13). The gate runs this with `--ignored`.
#[test]
#[ignore = "needs VTK's Python"]
fn oracle_golden_images_are_read_by_vtk_as_written() {
    const READ: &str = r#"
import sys, vtk
failed = []
def note(caller, event): failed.append(event)
for path in sys.argv[1:]:
    reader = vtk.vtkPNGReader()
    reader.AddObserver("ErrorEvent", note)
    reader.AddObserver("WarningEvent", note)
    reader.GetExecutive().AddObserver("ErrorEvent", note)
    reader.SetFileName(path)
    reader.Update()
    image = reader.GetOutput()
    scalars = image.GetPointData().GetScalars()
    if failed or scalars is None:
        sys.exit(f"{path}: {failed}")
    width, height, _ = image.GetDimensions()
    data = bytes(scalars.GetValue(i) for i in range(scalars.GetNumberOfValues()))
    rows = [data[r * 4 * width:(r + 1) * 4 * width] for r in range(height)]
    print(width, height, scalars.GetNumberOfComponents(), b"".join(reversed(rows)).hex())
"#;
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(2).unwrap().to_path_buf();
    let paths = golden_paths();
    let read = Command::new(root.join("out/vtk-venv/bin/python"))
        .args(["-I", "-c", READ])
        .args(&paths)
        .output()
        .expect("VTK's Python, installed as TESTING.md §3 says");
    let stdout = String::from_utf8(read.stdout).unwrap();
    assert!(read.status.success(), "{stdout}{}", String::from_utf8_lossy(&read.stderr));
    let expected: Vec<String> = paths
        .iter()
        .map(|path| {
            let (width, height, pixels) = png::read(path);
            let hex: String = pixels.iter().map(|b| format!("{b:02x}")).collect();
            format!("{width} {height} 4 {hex}")
        })
        .collect();
    assert_eq!(stdout.lines().collect::<Vec<_>>(), expected);
}
