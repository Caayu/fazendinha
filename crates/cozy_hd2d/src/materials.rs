//! Custom HD-2D materials, embedded WESL shaders, splat-map texture, and graphics profiles
//! (`Desktop` vs `Web`).

use bevy::{
    asset::{uuid_handle, RenderAssetUsages},
    image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor},
    pbr::{ExtendedMaterial, MaterialExtension, MaterialPlugin},
    prelude::*,
    render::render_resource::{AsBindGroup, Extent3d, ShaderType, TextureDimension, TextureFormat},
    shader::ShaderRef,
};
use fazendinha_wasm::{
    types::MapId,
    world::{Game, FARM_H, FARM_W},
};

pub const TERRAIN_SHADER_HANDLE: Handle<Shader> =
    uuid_handle!("9f4a21c8-71d2-4b28-8e51-22a1b43e0101");
pub const WATER_SHADER_HANDLE: Handle<Shader> =
    uuid_handle!("9f4a21c8-71d2-4b28-8e51-22a1b43e0102");
pub const WIND_SHADER_HANDLE: Handle<Shader> =
    uuid_handle!("9f4a21c8-71d2-4b28-8e51-22a1b43e0103");

/// Graphics profile shared across Windows Native and Browser WebGPU.
#[derive(Resource, Clone, Copy, Debug, PartialEq, Eq)]
pub enum GraphicsProfile {
    Desktop,
    Web,
}

impl GraphicsProfile {
    pub fn default_for_platform() -> Self {
        if cfg!(target_arch = "wasm32") {
            Self::Web
        } else {
            Self::Desktop
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Desktop => "Desktop",
            Self::Web => "Web",
        }
    }

    pub fn shadow_map_size(self) -> usize {
        match self {
            Self::Desktop => 2048,
            Self::Web => 1024,
        }
    }

    pub fn shadow_cascades(self) -> usize {
        match self {
            Self::Desktop => 3,
            Self::Web => 2,
        }
    }

    pub fn meadow_tufts_per_tile(self) -> u32 {
        match self {
            Self::Desktop => 4,
            Self::Web => 2,
        }
    }

    pub fn point_light_shadows(self) -> bool {
        false
    }
}

#[derive(Clone, Copy, Debug, Reflect, ShaderType)]
pub struct TerrainParams {
    pub map_size: Vec2,
    pub sun_warmth: f32,
    pub dapple_strength: f32,
}

#[derive(Asset, AsBindGroup, Reflect, Debug, Clone)]
pub struct TerrainExtension {
    #[uniform(100)]
    pub params: TerrainParams,
    #[texture(101)]
    #[sampler(102)]
    pub splat_tex: Handle<Image>,
}

impl MaterialExtension for TerrainExtension {
    fn fragment_shader() -> ShaderRef {
        ShaderRef::Handle(TERRAIN_SHADER_HANDLE)
    }
}

pub type TerrainMaterial = ExtendedMaterial<StandardMaterial, TerrainExtension>;

#[derive(Clone, Copy, Debug, Reflect, ShaderType)]
pub struct WaterParams {
    pub shallow_color: Vec4,
    pub deep_color: Vec4,
    pub foam_color: Vec4,
    pub sparkle_intensity: f32,
    pub _pad: Vec3,
}

#[derive(Asset, AsBindGroup, Reflect, Debug, Clone)]
pub struct WaterExtension {
    #[uniform(100)]
    pub params: WaterParams,
}

impl MaterialExtension for WaterExtension {
    fn fragment_shader() -> ShaderRef {
        ShaderRef::Handle(WATER_SHADER_HANDLE)
    }
}

pub type WaterMaterial = ExtendedMaterial<StandardMaterial, WaterExtension>;

#[derive(Clone, Copy, Debug, Reflect, ShaderType)]
pub struct WindParams {
    pub strength: f32,
    pub speed: f32,
    pub anchor_y: f32,
    pub height_scale: f32,
}

#[derive(Asset, AsBindGroup, Reflect, Debug, Clone)]
pub struct WindExtension {
    #[uniform(100)]
    pub wind: WindParams,
}

impl MaterialExtension for WindExtension {
    fn vertex_shader() -> ShaderRef {
        ShaderRef::Handle(WIND_SHADER_HANDLE)
    }
}

pub type WindMaterial = ExtendedMaterial<StandardMaterial, WindExtension>;

/// Holds shared material handles so scene entities batch cleanly without material proliferation.
#[derive(Resource, Clone)]
pub struct SharedMaterials {
    pub terrain: Handle<TerrainMaterial>,
    pub splat_image: Handle<Image>,
    pub water: Handle<WaterMaterial>,
    pub tree_canopy_wind: Handle<WindMaterial>,
    pub meadow_foliage_wind: Handle<WindMaterial>,
    pub plaster_cream: Handle<StandardMaterial>,
    pub timber_walnut: Handle<StandardMaterial>,
    pub timber_oak: Handle<StandardMaterial>,
    pub roof_terracotta: Handle<StandardMaterial>,
    pub barn_red: Handle<StandardMaterial>,
    pub coop_sage: Handle<StandardMaterial>,
    pub stone_warm: Handle<StandardMaterial>,
    pub brick_chimney: Handle<StandardMaterial>,
    pub iron_dark: Handle<StandardMaterial>,
    pub window_glow: Handle<StandardMaterial>,
    pub lantern_glow: Handle<StandardMaterial>,
    pub shadow_disc: Handle<StandardMaterial>,
    pub tile_selector: Handle<StandardMaterial>,
    pub smoke_puff: Handle<StandardMaterial>,
    pub firefly_glow: Handle<StandardMaterial>,
}

pub struct CozyMaterialsPlugin;

impl Plugin for CozyMaterialsPlugin {
    fn build(&self, app: &mut App) {
        {
            let mut shaders = app.world_mut().resource_mut::<Assets<Shader>>();
            let _ = shaders.insert(
                &TERRAIN_SHADER_HANDLE,
                Shader::from_wesl(
                    include_str!("../assets/shaders/terrain.wesl"),
                    "shaders/terrain.wesl",
                ),
            );
            let _ = shaders.insert(
                &WATER_SHADER_HANDLE,
                Shader::from_wesl(
                    include_str!("../assets/shaders/water.wesl"),
                    "shaders/water.wesl",
                ),
            );
            let _ = shaders.insert(
                &WIND_SHADER_HANDLE,
                Shader::from_wesl(
                    include_str!("../assets/shaders/wind_foliage.wesl"),
                    "shaders/wind_foliage.wesl",
                ),
            );
        }

        app.add_plugins((
            MaterialPlugin::<TerrainMaterial>::default(),
            MaterialPlugin::<WaterMaterial>::default(),
            MaterialPlugin::<WindMaterial>::default(),
        ));
    }
}

/// Builds a crisp nearest-neighbor RGBA8 Bevy `Image` for pixel-art sprites and UI icons.
pub fn make_pixel_art_image(width: u32, height: u32, rgba: Vec<u8>) -> Image {
    let mut img = Image::new(
        Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        rgba,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
    );
    img.sampler = ImageSampler::nearest();
    img
}

/// Builds the `44x32` linear-filtered terrain splat texture encoding paths, stone banks, tilled soil, and moisture.
pub fn build_splat_bytes(game: &Game) -> Vec<u8> {
    let mut bytes = vec![0u8; FARM_W * FARM_H * 4];
    for ty in 0..FARM_H {
        for tx in 0..FARM_W {
            let t = game.get_tile(MapId::Farm, tx as i32, ty as i32);
            let plot = game.farm_plots[ty * FARM_W + tx];

            // R channel: 0 = grass, 128 = dirt path / courtyard, 255 = stone / pond cobble
            let mut surface_r = match t {
                1 => 128u8,
                2 => 255u8,
                3 => 235u8,
                7 => 140u8,
                _ => 0u8,
            };

            // Add a natural sandy/cobble shoreline halo right around the pond (x 4..=9, y 23..=27)
            if surface_r == 0 && (3..=10).contains(&tx) && (22..=28).contains(&ty) {
                surface_r = 128;
            }
            // Add warm packed-earth courtyard around Barn/Coop doors & Shipping Bin
            if surface_r == 0
                && (((28..=32).contains(&tx) && (6..=7).contains(&ty))
                    || ((35..=37).contains(&tx) && ty == 6)
                    || ((11..=16).contains(&tx) && ty == 7))
            {
                surface_r = 128;
            }

            let idx = (ty * FARM_W + tx) * 4;
            bytes[idx] = surface_r;
            bytes[idx + 1] = if plot.tilled { 255 } else { 0 };
            bytes[idx + 2] = if plot.watered { 255 } else { 0 };
            bytes[idx + 3] = 255;
        }
    }
    bytes
}

pub fn create_shared_materials(
    images: &mut Assets<Image>,
    std_mats: &mut Assets<StandardMaterial>,
    terrain_mats: &mut Assets<TerrainMaterial>,
    water_mats: &mut Assets<WaterMaterial>,
    wind_mats: &mut Assets<WindMaterial>,
    game: &Game,
) -> SharedMaterials {
    let mut splat_img = Image::new(
        Extent3d {
            width: FARM_W as u32,
            height: FARM_H as u32,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        build_splat_bytes(game),
        TextureFormat::Rgba8Unorm,
        RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
    );
    splat_img.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::ClampToEdge,
        address_mode_v: ImageAddressMode::ClampToEdge,
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        mipmap_filter: ImageFilterMode::Nearest,
        ..Default::default()
    });
    let splat_image = images.add(splat_img);

    let terrain = terrain_mats.add(TerrainMaterial {
        base: StandardMaterial {
            base_color: Color::WHITE,
            perceptual_roughness: 0.88,
            reflectance: 0.22,
            ..Default::default()
        },
        extension: TerrainExtension {
            params: TerrainParams {
                map_size: Vec2::new(FARM_W as f32, FARM_H as f32),
                sun_warmth: 1.0,
                dapple_strength: 0.85,
            },
            splat_tex: splat_image.clone(),
        },
    });

    let water = water_mats.add(WaterMaterial {
        base: StandardMaterial {
            base_color: Color::WHITE,
            alpha_mode: AlphaMode::Blend,
            perceptual_roughness: 0.12,
            reflectance: 0.65,
            ..Default::default()
        },
        extension: WaterExtension {
            params: WaterParams {
                shallow_color: Vec4::new(0.18, 0.80, 0.86, 1.0),
                deep_color: Vec4::new(0.06, 0.44, 0.74, 1.0),
                foam_color: Vec4::new(0.94, 0.99, 1.00, 1.0),
                sparkle_intensity: 0.85,
                _pad: Vec3::ZERO,
            },
        },
    });

    let tree_canopy_wind = wind_mats.add(WindMaterial {
        base: StandardMaterial {
            base_color: Color::WHITE,
            perceptual_roughness: 0.78,
            reflectance: 0.24,
            ..Default::default()
        },
        extension: WindExtension {
            wind: WindParams {
                strength: 0.085,
                speed: 1.55,
                anchor_y: 1.15,
                height_scale: 2.35,
            },
        },
    });

    let meadow_foliage_wind = wind_mats.add(WindMaterial {
        base: StandardMaterial {
            base_color: Color::WHITE,
            perceptual_roughness: 0.76,
            reflectance: 0.22,
            cull_mode: None,
            ..Default::default()
        },
        extension: WindExtension {
            wind: WindParams {
                strength: 0.065,
                speed: 2.15,
                anchor_y: 0.0,
                height_scale: 0.42,
            },
        },
    });

    SharedMaterials {
        terrain,
        splat_image,
        water,
        tree_canopy_wind,
        meadow_foliage_wind,
        plaster_cream: std_mats.add(StandardMaterial {
            base_color: Color::srgb(0.96, 0.92, 0.84),
            perceptual_roughness: 0.86,
            reflectance: 0.20,
            ..Default::default()
        }),
        timber_walnut: std_mats.add(StandardMaterial {
            base_color: Color::srgb(0.35, 0.22, 0.14),
            perceptual_roughness: 0.82,
            reflectance: 0.22,
            ..Default::default()
        }),
        timber_oak: std_mats.add(StandardMaterial {
            base_color: Color::srgb(0.58, 0.39, 0.23),
            perceptual_roughness: 0.80,
            reflectance: 0.24,
            ..Default::default()
        }),
        roof_terracotta: std_mats.add(StandardMaterial {
            base_color: Color::srgb(0.74, 0.34, 0.24),
            perceptual_roughness: 0.74,
            reflectance: 0.28,
            ..Default::default()
        }),
        barn_red: std_mats.add(StandardMaterial {
            base_color: Color::srgb(0.68, 0.24, 0.21),
            perceptual_roughness: 0.82,
            reflectance: 0.22,
            ..Default::default()
        }),
        coop_sage: std_mats.add(StandardMaterial {
            base_color: Color::srgb(0.54, 0.68, 0.49),
            perceptual_roughness: 0.80,
            reflectance: 0.22,
            ..Default::default()
        }),
        stone_warm: std_mats.add(StandardMaterial {
            base_color: Color::srgb(0.62, 0.61, 0.58),
            perceptual_roughness: 0.90,
            reflectance: 0.18,
            ..Default::default()
        }),
        brick_chimney: std_mats.add(StandardMaterial {
            base_color: Color::srgb(0.66, 0.35, 0.28),
            perceptual_roughness: 0.88,
            reflectance: 0.18,
            ..Default::default()
        }),
        iron_dark: std_mats.add(StandardMaterial {
            base_color: Color::srgb(0.22, 0.24, 0.27),
            metallic: 0.65,
            perceptual_roughness: 0.45,
            ..Default::default()
        }),
        window_glow: std_mats.add(StandardMaterial {
            base_color: Color::srgb(0.62, 0.80, 0.94),
            emissive: LinearRgba::NONE,
            perceptual_roughness: 0.20,
            reflectance: 0.65,
            ..Default::default()
        }),
        lantern_glow: std_mats.add(StandardMaterial {
            base_color: Color::srgb(0.95, 0.88, 0.72),
            emissive: LinearRgba::rgb(0.3, 0.2, 0.08),
            perceptual_roughness: 0.28,
            ..Default::default()
        }),
        shadow_disc: std_mats.add(StandardMaterial {
            base_color: Color::srgba(0.07, 0.11, 0.20, 0.22),
            alpha_mode: AlphaMode::Blend,
            unlit: true,
            depth_bias: 2.0,
            ..Default::default()
        }),
        tile_selector: std_mats.add(StandardMaterial {
            base_color: Color::srgba(1.0, 0.95, 0.62, 0.82),
            emissive: LinearRgba::rgb(0.55, 0.48, 0.16),
            alpha_mode: AlphaMode::Blend,
            unlit: true,
            depth_bias: 4.0,
            ..Default::default()
        }),
        smoke_puff: std_mats.add(StandardMaterial {
            base_color: Color::srgba(0.95, 0.96, 0.98, 0.42),
            alpha_mode: AlphaMode::Blend,
            unlit: true,
            ..Default::default()
        }),
        firefly_glow: std_mats.add(StandardMaterial {
            base_color: Color::srgba(0.96, 0.92, 0.46, 0.92),
            emissive: LinearRgba::rgb(2.4, 2.0, 0.45),
            alpha_mode: AlphaMode::Blend,
            unlit: true,
            ..Default::default()
        }),
    }
}
