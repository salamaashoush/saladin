//! Render layer: procedural model meshes, instanced drawing of sim entities,
//! LOD, and visual effects. Pure render — never writes sim state.

pub mod ghost;
pub mod color_grading;
pub mod animal_render;
pub mod humanoid;
pub mod launch;
pub mod deform;
pub mod mounted;
pub mod picking;
pub mod groundcover;
pub mod groundcover_material;
pub mod readiness;
pub mod models;
pub mod inspect;
pub mod sync;
pub mod terrain_material;
pub mod surface_material;
pub mod trails;
pub mod terrain_chunks;
pub mod substrate;
pub mod channel_surface;
pub mod water_material;
