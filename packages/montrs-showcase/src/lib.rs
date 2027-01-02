//! 3D modeling demos built with MontRS's geometry stack.

use montrs_modeling::{BoolOp, Face, PolyMesh, Vec3};

pub mod pelican;
pub use pelican::{PIPE_SOURCE as PELICAN_PIPE_SOURCE, pelican_bike_mesh};
/// Source for the pelican Rust showcase, without the repository license header.
pub fn pelican_rust_source() -> &'static str {
    let source = include_str!("pelican.rs");
    source
        .find("use montrs_modeling")
        .map(|index| &source[index..])
        .unwrap_or(source)
}

/// One 3D demo built with MontRS.
#[derive(Debug, Clone)]
pub struct Demo {
    pub id: &'static str,
    pub title: &'static str,
    pub category: &'static str,
    pub summary: &'static str,
    pub language: &'static str,
    pub source: String,
    pub mesh: PolyMesh,
    pub stats: DemoStats,
    pub preview: String,
}

/// Computed facts and export sizes for a demo mesh.
#[derive(Debug, Clone)]
pub struct DemoStats {
    pub vertices: usize,
    pub faces: usize,
    pub volume: f64,
    pub min: [f64; 3],
    pub max: [f64; 3],
    pub stl_bytes: usize,
    pub glb_bytes: usize,
    pub step_bytes: usize,
}

const FLANGE_SOURCE: &str = "bore = cyl(0.5, 1.0, 32)
bolt_a = cyl(0.25, 1.0, 24) | translate(1.4, 0.5, 0)
bolt_b = cyl(0.25, 1.0, 24) | translate(-1.4, 0.5, 0)
bolt_c = cyl(0.25, 1.0, 24) | translate(1.4, -0.5, 0)
bolt_d = cyl(0.25, 1.0, 24) | translate(-1.4, -0.5, 0)
flange = box(4.0, 2.0, 0.4) | cut(bore) | cut(bolt_a) | cut(bolt_b) | \
                             cut(bolt_c) | cut(bolt_d)";

const BRACKET_SOURCE: &str = "horiz = box(2.0, 1.0, 0.4) | translate(0, 0, \
                              -0.8)
vert = box(0.4, 1.0, 2.0) | translate(-0.8, 0, 0)
body = horiz | union(vert)
hole_z = cyl(0.25, 1.0, 24) | translate(0.4, 0, -0.8)
hole_x = cyl(0.25, 1.0, 24) | rotate(y, 90) | translate(-0.8, 0, 0.4)
bracket = body | cut(hole_z) | cut(hole_x)";

const TEE_SOURCE: &str = "main = cyl(0.6, 4.0, 32) | rotate(y, 90)
branch = cyl(0.5, 2.0, 32) | translate(0, 0, 1.0)
body = main | union(branch)
bore_h = cyl(0.4, 4.4, 32) | rotate(y, 90)
bore_v = cyl(0.32, 2.4, 32) | translate(0, 0, 1.2)
tee = body | cut(bore_h) | cut(bore_v)";

const ENCLOSURE_SOURCE: &str = "outer = box(2.4, 1.6, 1.0) | translate(0, 0, \
                                0.5)
inner = box(2.1, 1.3, 1.2) | translate(0, 0, 0.75)
enclosure = outer | cut(inner) | bevel(sides, 0.06)";

const HEX_NUT_SOURCE: &str = "bore = cyl(0.5, 1.2, 32)
nut = cyl(1.0, 0.8, 6) | bevel(top, 0.1) | bevel(bottom, 0.1) | cut(bore)";

pub(crate) const MUG_CUP_SOURCE: &str = "outer = cyl(0.6, 1.4, 32) | \
                                         translate(0, 0, 0.7)
cavity = cyl(0.48, 1.4, 32) | translate(0, 0, 0.84)
cup = outer | cut(cavity)";

const MUG_SOURCE: &str = "outer = cyl(0.6, 1.4, 32) | translate(0, 0, 0.7)
cavity = cyl(0.48, 1.4, 32) | translate(0, 0, 0.84)
cup = outer | cut(cavity)

// handle: swept tube along a C-arc, unioned with the cup
let handle = mug_handle_mesh(); // 12 x 8 swept rings
let mug = montrs_modeling::boolean_mesh(&cup, &handle, BoolOp::Union, 1);";

const BOWL_SOURCE: &str = "// montrs-cad revolve: closed CCW (radius, z) \
                           profile
const PROFILE: &[[f64; 2]] = &[
    [0.0, 0.0], [0.55, 0.0], [0.55, 0.15], [0.22, 0.15],
    [0.22, 0.60], [0.35, 0.60], [1.00, 1.30], [0.90, 1.30],
    [0.30, 0.70], [0.0, 0.70],
];
let bowl = montrs_cad::revolve(PROFILE, 48).unwrap();";

const PAWN_SOURCE: &str = "// montrs-cad revolve: profile + spherical head arc
let mut profile = vec![
    [0.0, 0.0], [0.65, 0.0], [0.65, 0.20], [0.55, 0.20],
    [0.28, 0.70], [0.20, 1.40], [0.36, 1.40], [0.36, 1.55],
    [0.20, 1.55], [0.20, z_join],
];
let a0 = ((z_join - 2.02) / 0.38).asin();
for k in 1..14 {
    let a = a0 + (FRAC_PI_2 - a0) * k as f64 / 14.0;
    profile.push([0.38 * a.cos(), 2.02 + 0.38 * a.sin()]);
}
profile.push([0.0, 2.40]);
let pawn = montrs_cad::revolve(&profile, 32).unwrap();";

pub(crate) fn eval_pipe(script: &str) -> Result<PolyMesh, String> {
    let result = montrs_lang::eval(script).map_err(|e| e.to_string())?;
    result
        .last_mesh()
        .cloned()
        .ok_or_else(|| "pipe script produced no mesh".to_string())
}

pub(crate) fn mug_handle_mesh() -> Result<PolyMesh, String> {
    let n_arc = 12usize;
    let n_ring = 8usize;
    let r_tube = 0.08f64;
    let rx = 0.42f64;
    let rz = 0.35f64;
    let mut verts: Vec<Vec3> = Vec::new();
    let mut rings: Vec<Vec<usize>> = Vec::new();
    for i in 0..=n_arc {
        let t = -std::f64::consts::FRAC_PI_2
            + std::f64::consts::PI * (i as f64) / (n_arc as f64);
        let cx = 0.55 + rx * t.cos();
        let cz = 0.70 + rz * t.sin();
        let tx = -rx * t.sin();
        let tz = rz * t.cos();
        let normal = Vec3::new(tz, 0.0, -tx).normalized();
        let mut ring = Vec::with_capacity(n_ring);
        for j in 0..n_ring {
            let a = std::f64::consts::TAU * (j as f64) / (n_ring as f64);
            let p = Vec3::new(cx, 0.0, cz)
                + normal * (r_tube * a.cos())
                + Vec3::Y * (r_tube * a.sin());
            let idx = verts.len();
            verts.push(p);
            ring.push(idx);
        }
        rings.push(ring);
    }
    let mut faces: Vec<Face> = Vec::new();
    for i in 0..n_arc {
        for j in 0..n_ring {
            let jn = (j + 1) % n_ring;
            faces.push(Face::new(vec![
                rings[i][j],
                rings[i][jn],
                rings[i + 1][jn],
                rings[i + 1][j],
            ]));
        }
    }
    let mut start_cap = rings[0].clone();
    start_cap.reverse();
    faces.push(Face::new(start_cap));
    faces.push(Face::new(rings[n_arc].clone()));
    Ok(PolyMesh::new(verts, faces))
}

fn pedestal_bowl_mesh() -> Result<PolyMesh, String> {
    let profile = [
        [0.0, 0.0],
        [0.55, 0.0],
        [0.55, 0.15],
        [0.22, 0.15],
        [0.22, 0.60],
        [0.35, 0.60],
        [1.00, 1.30],
        [0.90, 1.30],
        [0.30, 0.70],
        [0.0, 0.70],
    ];
    montrs_cad::revolve(&profile, 48).map_err(|e| e.to_string())
}

fn chess_pawn_mesh() -> Result<PolyMesh, String> {
    let z_join = 2.02 - (0.38f64 * 0.38 - 0.20 * 0.20).sqrt();
    let mut profile: Vec<[f64; 2]> = vec![
        [0.0, 0.0],
        [0.65, 0.0],
        [0.65, 0.20],
        [0.55, 0.20],
        [0.28, 0.70],
        [0.20, 1.40],
        [0.36, 1.40],
        [0.36, 1.55],
        [0.20, 1.55],
        [0.20, z_join],
    ];
    let a0 = ((z_join - 2.02) / 0.38).asin();
    for k in 1..14 {
        let a = a0 + (std::f64::consts::FRAC_PI_2 - a0) * (k as f64) / 14.0;
        profile.push([0.38 * a.cos(), 2.02 + 0.38 * a.sin()]);
    }
    profile.push([0.0, 2.40]);
    montrs_cad::revolve(&profile, 32).map_err(|e| e.to_string())
}

fn mug_mesh() -> Result<PolyMesh, String> {
    let cup = eval_pipe(MUG_CUP_SOURCE)?;
    let handle = mug_handle_mesh()?;
    Ok(montrs_modeling::boolean_mesh(
        &cup,
        &handle,
        BoolOp::Union,
        1,
    ))
}

fn compute_stats(mesh: &PolyMesh) -> DemoStats {
    let (min, max) =
        montrs_modeling::mesh_bounds(mesh).unwrap_or((Vec3::ZERO, Vec3::ZERO));
    let stl_bytes = montrs_print::export_stl_binary(mesh)
        .map(|b| b.len())
        .unwrap_or(0);
    let glb_bytes = montrs_modeling::export::glb_bytes(
        mesh,
        &montrs_modeling::ExportSettings::default(),
    )
    .len();
    let step_bytes =
        montrs_cad::export_step(mesh).map(|s| s.len()).unwrap_or(0);
    DemoStats {
        vertices: mesh.verts.len(),
        faces: mesh.faces.len(),
        volume: montrs_modeling::mesh_volume(mesh),
        min: [min.x, min.y, min.z],
        max: [max.x, max.y, max.z],
        stl_bytes,
        glb_bytes,
        step_bytes,
    }
}

fn make_demo(
    id: &'static str,
    title: &'static str,
    category: &'static str,
    summary: &'static str,
    language: &'static str,
    source: &str,
    mesh: PolyMesh,
) -> Demo {
    let stats = compute_stats(&mesh);
    let preview = montrs_modeling::preview::render_svg(&mesh, 480, 320);
    Demo {
        id,
        title,
        category,
        summary,
        language,
        source: source.to_string(),
        mesh,
        stats,
        preview,
    }
}

/// Build all showcase demos. Panics only if an internal demo script regresses
/// (covered by unit tests).
pub fn all_demos() -> Vec<Demo> {
    let flange = eval_pipe(FLANGE_SOURCE).expect("flange_plate demo");
    let bracket = eval_pipe(BRACKET_SOURCE).expect("l_bracket demo");
    let tee = eval_pipe(TEE_SOURCE).expect("pipe_tee demo");
    let enclosure =
        eval_pipe(ENCLOSURE_SOURCE).expect("beveled_enclosure demo");
    let hex_nut = eval_pipe(HEX_NUT_SOURCE).expect("hex_nut demo");
    let mug = mug_mesh().expect("subdiv_mug demo");
    let bowl = pedestal_bowl_mesh().expect("pedestal_bowl demo");
    let pawn = chess_pawn_mesh().expect("chess_pawn demo");

    vec![
        make_demo(
            "flange_plate",
            "Mounting Flange Plate",
            "Boolean",
            "4.0 x 2.0 x 0.4 plate with a 1.0 bore and four 0.5 bolt holes — \
             five sequential boolean cuts into one solid.",
            "Pipe",
            FLANGE_SOURCE,
            flange,
        ),
        make_demo(
            "l_bracket",
            "Drilled L-Bracket",
            "Boolean",
            "2.0 x 1.0 x 2.0 L-bracket unioned from two 0.4-wall plates, then \
             drilled along Z and X.",
            "Pipe",
            BRACKET_SOURCE,
            bracket,
        ),
        make_demo(
            "pipe_tee",
            "Hollow Pipe T-Junction",
            "Boolean",
            "Hollow T-junction: 1.2 main pipe along X, 1.0 branch up +Z, with \
             internal bores 0.8 and 0.64.",
            "Pipe",
            TEE_SOURCE,
            tee,
        ),
        make_demo(
            "beveled_enclosure",
            "Beveled Electronics Enclosure",
            "Assembly",
            "Open-top 2.4 x 1.6 x 1.0 enclosure with 0.15 walls and floor; \
             outer side faces beveled.",
            "Pipe",
            ENCLOSURE_SOURCE,
            enclosure,
        ),
        make_demo(
            "hex_nut",
            "Chamfered Hex Nut",
            "Assembly",
            "Regular hexagonal prism (circumradius 1.0, height 0.8) with rim \
             bevels and a 1.0 through-bore.",
            "Pipe",
            HEX_NUT_SOURCE,
            hex_nut,
        ),
        make_demo(
            "subdiv_mug",
            "Coffee Mug with Handle",
            "Organic",
            "Hollow 1.2 x 1.4 mug with a 0.14 floor; swept-tube C-handle \
             unioned on +X by the boolean kernel.",
            "Pipe + Rust",
            MUG_SOURCE,
            mug,
        ),
        make_demo(
            "pedestal_bowl",
            "Smooth Pedestal Bowl",
            "Organic",
            "Revolved bowl: 1.1 foot, 0.44 stem, flared to 2.0 diameter at \
             height 1.3 with a 0.10 wall.",
            "Rust + Cad",
            BOWL_SOURCE,
            bowl,
        ),
        make_demo(
            "chess_pawn",
            "Stylized Chess Pawn",
            "Organic",
            "Revolved 2.40-tall pawn: 1.3 base, tapered skirt, collar, neck, \
             and 0.76 spherical head.",
            "Rust + Cad",
            PAWN_SOURCE,
            pawn,
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_demos_build_meshes_with_exports() {
        let demos = all_demos();
        assert_eq!(demos.len(), 8);
        for demo in &demos {
            assert!(demo.stats.vertices > 0, "{} has no vertices", demo.id);
            assert!(demo.stats.faces > 0, "{} has no faces", demo.id);
            assert!(
                demo.stats.volume > 0.0,
                "{} has non-positive volume {}",
                demo.id,
                demo.stats.volume
            );
            assert!(
                demo.preview.contains("<polygon"),
                "{} preview has no polygons",
                demo.id
            );
            assert!(
                demo.stats.stl_bytes > 0
                    && demo.stats.glb_bytes > 0
                    && demo.stats.step_bytes > 0,
                "{} exports missing",
                demo.id
            );
            println!(
                "{}: v={} f={} vol={:.4} stl={} glb={} step={}",
                demo.id,
                demo.stats.vertices,
                demo.stats.faces,
                demo.stats.volume,
                demo.stats.stl_bytes,
                demo.stats.glb_bytes,
                demo.stats.step_bytes
            );
        }
    }

    #[test]
    fn pelican_sources_execute() {
        let mesh = pelican_bike_mesh();
        assert!(!mesh.verts.is_empty() && !mesh.faces.is_empty());
        assert!(!pelican_rust_source().trim().is_empty());
        assert!(pelican_rust_source().starts_with("use montrs_modeling"));
        let pipe = eval_pipe(PELICAN_PIPE_SOURCE).expect("pelican pipe");
        assert!(!pipe.verts.is_empty() && !pipe.faces.is_empty());
    }
}
