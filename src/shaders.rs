//! Assemble the same WGSL sources for WebGPU and the Naga tests.

macro_rules! scene {
    ($($file:literal),+) => {
        concat!(include_str!("shaders/scene.wgsl"), $(include_str!($file)),+)
    };
}

pub const DISK_COMPUTE: &str = include_str!("shaders/disk_compute.wgsl");
pub const BACKDROP: &str = scene!("shaders/noise.wgsl", "shaders/backdrop.wgsl");
pub const NEBULA_DISK: &str = scene!("shaders/nebula_disk.wgsl");
pub const PARTICLES: &str = scene!("shaders/particles.wgsl");
pub const PLANETS: &str = scene!("shaders/noise.wgsl", "shaders/planets.wgsl");
pub const OVERLAYS: &str = scene!("shaders/overlays.wgsl");
pub const CINEMA: &str = concat!(
    include_str!("shaders/noise.wgsl"),
    include_str!("shaders/cinema.wgsl")
);
pub const POST: &str = include_str!("shaders/post.wgsl");

#[cfg(test)]
pub const PROGRAMS: [(&str, &str, &[&str]); 8] = [
    (
        "cinema",
        CINEMA,
        &["vs_main", "fs_main", "vs_spark", "fs_spark"],
    ),
    ("disk_compute", DISK_COMPUTE, &["main"]),
    ("backdrop", BACKDROP, &["vs_main", "fs_bake_mw", "fs_main"]),
    ("nebula_disk", NEBULA_DISK, &["vs_main", "fs_main"]),
    ("particles", PARTICLES, &["vs_main", "fs_main"]),
    ("planets", PLANETS, &["vs_main", "fs_main"]),
    ("overlays", OVERLAYS, &["vs_main", "fs_main"]),
    (
        "post",
        POST,
        &[
            "vs_full",
            "fs_nebula_upsample",
            "fs_bright",
            "fs_downsample",
            "fs_blur_h",
            "fs_blur_v",
            "fs_composite",
        ],
    ),
];
