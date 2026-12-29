//! HLAM renderer, cameras and scene state. Rune-UI-free (CPU reference rasterizer + PNG capture).

#![forbid(unsafe_code)]

pub mod background;
pub mod camera;
pub mod diff;
pub mod gpu;
pub mod image;
pub mod legacy_gpu;
pub mod png;
pub mod render;
pub mod scene;
pub mod texture;

pub use background::{BackgroundFit, BackgroundImage, fit_background_rect};
pub use diff::{DiffStats, compare_images, passes};
pub use gpu::GpuRenderer;
pub use image::RenderImage;
pub use legacy_gpu::{LegacyGpuRenderer, ModelPlacement};
pub use render::{RenderModel, render_model};
pub use scene::{DisplayFlag, Light, RenderMode, SceneState};

pub use glam;
