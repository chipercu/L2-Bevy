use super::{TerrainMaterial, TerrainState, camera_start};
use bevy::{camera_controller::free_camera::FreeCameraState, prelude::*};

const MODES: [&str; 3] = ["flat", "all layers", "active layers"];
const WARMUP: usize = 60;
const SAMPLES: usize = 240;

#[derive(Resource, Default)]
pub struct Benchmark {
    run: Option<Run>,
    pub report: String,
    status: String,
}

struct Run {
    near: bool,
    mode: usize,
    frames: usize,
    samples: Vec<f64>,
    camera: Transform,
    enabled: bool,
    debug: Vec4,
    size: UVec2,
}

impl Benchmark {
    pub fn status(&self) -> String {
        if let Some(run) = &self.run {
            let total = MODES.len() * (WARMUP + SAMPLES);
            let done = run.mode * (WARMUP + SAMPLES) + run.frames;
            let percent = done * 100 / total;
            let filled = percent / 5;
            let phase = if run.frames < WARMUP {
                format!("Warmup {}/{}", run.frames, WARMUP)
            } else {
                format!("Sampling {}/{}", run.samples.len(), SAMPLES)
            };
            format!(
                "BENCHMARK RUNNING | {} | Mode {}/{}: {}\n[{}{}] {}% | {} | Esc: cancel",
                if run.near { "N / seam" } else { "B / overview" },
                run.mode + 1,
                MODES.len(),
                MODES[run.mode],
                "#".repeat(filled),
                "-".repeat(20 - filled),
                percent,
                phase
            )
        } else if self.status.is_empty() {
            "BENCHMARK READY | B: overview | N: seam".into()
        } else {
            self.status.clone()
        }
    }
}

pub fn idle(bench: Res<Benchmark>) -> bool {
    bench.run.is_none()
}

fn summary(samples: &mut [f64]) -> String {
    samples.sort_by(f64::total_cmp);
    let p = |percent: usize| samples[(percent * samples.len()).div_ceil(100) - 1];
    let fps = 1000. * samples.len() as f64 / samples.iter().sum::<f64>();
    format!(
        "{fps:.1} FPS | P50/P95/P99 {:.2}/{:.2}/{:.2} ms",
        p(50),
        p(95),
        p(99)
    )
}

pub fn update(
    keys: Res<ButtonInput<KeyCode>>,
    time: Res<Time<Real>>,
    state: Res<TerrainState>,
    chunks: Res<super::Residency>,
    windows: Query<&Window, With<bevy::window::PrimaryWindow>>,
    mut cameras: Query<(&mut Transform, &mut FreeCameraState), With<Camera3d>>,
    mut bench: ResMut<Benchmark>,
    mut materials: ResMut<Assets<TerrainMaterial>>,
    images: Res<Assets<Image>>,
) {
    let (Ok(window), Ok((mut camera, mut controller))) = (windows.single(), cameras.single_mut())
    else {
        return;
    };
    let size = window.resolution.physical_size();
    if bench.run.is_none() {
        let near = keys.just_pressed(KeyCode::KeyN);
        if !near && !keys.just_pressed(KeyCode::KeyB) {
            return;
        }
        let Some((_, mat)) = materials.iter().next() else {
            return;
        };
        if !images.contains(&mat.diffuse) || !images.contains(&mat.weights) {
            bench.status = "BENCHMARK NOT STARTED | Waiting for textures; retry B/N".into();
            return;
        }
        let debug = mat.params.debug;
        bench.report = format!(
            "{} {}x{} | yaw={} holes={} stitch={} ordered={} | distance_culling={} lod={} gpu_height={} | {}x AF | 60 warmup + 240 frames/mode",
            if near { "seam" } else { "overview" },
            size.x,
            size.y,
            state.options.apply_yaw,
            state.options.show_hidden,
            state.stitch,
            state.ordered,
            state.distance_culling,
            state.adaptive_lod,
            state.gpu_active(),
            super::terrain_material::ANISOTROPY
        );
        bench.status.clear();
        bench.run = Some(Run {
            near,
            mode: 0,
            frames: 0,
            samples: Vec::with_capacity(SAMPLES),
            camera: *camera,
            enabled: controller.enabled,
            debug,
            size,
        });
        controller.enabled = false;
        *camera = if near {
            Transform::from_xyz(65., -15., 135.).looking_at(Vec3::new(40., -36., 172.), Vec3::Y)
        } else {
            camera_start()
        };
        for (_, mat) in materials.iter_mut() {
            mat.params.debug = Vec4::X.with_w(debug.w);
        }
        return;
    }
    let Benchmark {
        run,
        report,
        status,
    } = &mut *bench;
    let current = run.as_mut().unwrap();
    let reason = if keys.just_pressed(KeyCode::Escape) {
        Some("cancelled by user")
    } else if !window.focused {
        Some("window lost focus")
    } else if current.size != size {
        Some("resolution changed")
    } else {
        None
    };
    let interrupted = reason.is_some();
    if !interrupted {
        if !chunks.settled() {
            return;
        }
        current.frames += 1;
        if current.frames > WARMUP {
            current.samples.push(time.delta_secs_f64() * 1000.);
        }
        if current.samples.len() < SAMPLES {
            return;
        }
        let row = format!("{}: {}", MODES[current.mode], summary(&mut current.samples));
        info!("{row}");
        report.push('\n');
        report.push_str(&row);
        current.mode += 1;
        if current.mode < MODES.len() {
            current.samples.clear();
            current.frames = 0;
            for (_, mat) in materials.iter_mut() {
                mat.params.debug = (if current.mode == 1 {
                    Vec4::Z
                } else {
                    Vec4::ZERO
                })
                .with_w(current.debug.w);
            }
            return;
        }
    } else {
        *status = format!("BENCHMARK INTERRUPTED | {} | Retry B/N", reason.unwrap());
        report.push_str("\nInterrupted: ");
        report.push_str(reason.unwrap());
    }
    if !interrupted {
        *status = "BENCHMARK COMPLETE | 100% | Download benchmark-latest.json".into();
        let kind = if current.near { "seam" } else { "overview" };
        super::editor::publish(kind, report);
    }
    for (_, mat) in materials.iter_mut() {
        mat.params.debug = current.debug;
    }
    *camera = current.camera;
    controller.enabled = current.enabled;
    *run = None;
}

#[cfg(test)]
mod tests {
    #[test]
    fn percentile_and_fps_use_frame_intervals() {
        assert_eq!(
            super::summary(&mut [30., 10., 20., 20.]),
            "50.0 FPS | P50/P95/P99 20.00/30.00/30.00 ms"
        );
    }
}
