# 10 · Shaders: vento, água e terreno em WESL

> Pré-requisitos: [08-RENDERING-PIPELINE](08-RENDERING-PIPELINE.md), [09-MATHEMATICS](09-MATHEMATICS.md). Tempo de leitura: ~40 min.

## O que você vai aprender

* Como um shader próprio entra no Bevy 0.20 sem reescrever o PBR: `ExtendedMaterial` e
  `MaterialExtension`.
* Os dois lados do contrato de dados: struct Rust com `ShaderType`/`AsBindGroup` e struct WGSL com
  `@group`/`@binding`, incluindo as regras de alinhamento que mudam o tamanho do uniform.
* Cada fórmula de `wind_foliage.wesl` (vértice), `water.wesl` e `terrain.wesl` (fragmento), termo
  a termo, com unidade e efeito na tela.
* Equivalências com HLSL, Unreal e Unity, e o que muda (e o que não muda) entre desktop e WebGPU.

## Onde isso está no código

| Arquivo | O que procurar |
|---|---|
| [crates/cozy_hd2d/src/materials.rs](../../crates/cozy_hd2d/src/materials.rs) | `*Params`, `*Extension`, `impl MaterialExtension`, `CozyMaterialsPlugin`, `build_splat_bytes`, `season_grass_tint`, `create_terrain_material` |
| [crates/cozy_hd2d/assets/shaders/wind_foliage.wesl](../../crates/cozy_hd2d/assets/shaders/wind_foliage.wesl) | `@vertex fn vertex` |
| [crates/cozy_hd2d/assets/shaders/water.wesl](../../crates/cozy_hd2d/assets/shaders/water.wesl) | `hash21`, `wave_noise`, `@fragment fn fragment` |
| [crates/cozy_hd2d/assets/shaders/terrain.wesl](../../crates/cozy_hd2d/assets/shaders/terrain.wesl) | `value_noise`, `@fragment fn fragment` |
| [crates/cozy_hd2d/src/scene/ground.rs](../../crates/cozy_hd2d/src/scene/ground.rs) | `build_terrain_mesh`, `build_water_mesh` (o que chega em `uv`) |
| [crates/cozy_hd2d/src/lighting.rs](../../crates/cozy_hd2d/src/lighting.rs) | quem reescreve `dapple_strength`, `sun_warmth`, `sparkle_intensity` |

## 1. Como um shader entra no Bevy: `ExtendedMaterial`

Escrever um material do zero obrigaria a reimplementar luzes, sombras, neblina e tonemapping. O
Bevy oferece `ExtendedMaterial<B, E>`: um material base `B` (aqui sempre `StandardMaterial`) mais
uma extensão `E` que traz dados próprios e **substitui só os estágios que quiser**. O que a extensão
não substitui (`ShaderRef::Default`) continua sendo o shader do material base, inclusive o do
*prepass* e o dos mapas de sombra. `materials.rs`, a extensão do vento (comentários omitidos):

```rust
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
```

| Material | Estágio trocado | O resto vem do `StandardMaterial` |
|---|---|---|
| `WindMaterial` | vertex (`wind_foliage.wesl`) | fragment PBR, textura, alpha mask, prepass e sombra |
| `WaterMaterial` | fragment (`water.wesl`) | vertex, `AlphaMode::Blend` |
| `TerrainMaterial` | fragment (`terrain.wesl`) | vertex, prepass e sombra |
| `XrayMaterial` | nenhum; só `specialize` (profundidade `Always`, sem escrita) | tudo |

O texto dos shaders é **embutido no binário**. Em `CozyMaterialsPlugin::build`, cada arquivo entra
com `include_str!` em `Shader::from_wesl` sob um handle fixo criado por `uuid_handle!`, e um
`MaterialPlugin::<M>` por tipo prepara pipelines e extração:

```rust
            let _ = shaders.insert(
                &TERRAIN_SHADER_HANDLE,
                Shader::from_wesl(
                    include_str!("../assets/shaders/terrain.wesl"),
                    "shaders/terrain.wesl",
                ),
            );
```

WESL é WGSL com módulos (`import bevy_pbr::render::{...}`) e compilação condicional
(`@if(VERTEX_NORMALS)` ≈ `#ifdef`). Como o arquivo vai dentro do executável ou do `.wasm`, editar
um `.wesl` exige recompilar. Não há recarga a quente.

## 2. Bindings e uniforms: os dois lados do contrato

| Grupo | O que é | Quem preenche |
|---|---|---|
| 0 | visão: câmera, luzes, `globals.time` | Bevy |
| 2 | malha/instância: `world_from_local` | Bevy |
| 3 (`constants::MATERIAL_BIND_GROUP`) | material: 0–99 do `StandardMaterial`, **100+** da extensão | `#[derive(AsBindGroup)]` |

Os números em `#[uniform(100)]`, `#[texture(101)]` e `#[sampler(102)]` precisam bater com os
`@binding(...)` do WGSL. A struct Rust deriva `ShaderType` (crate `encase`), que grava os bytes
seguindo as mesmas regras de alinhamento do WGSL. `water.wesl` (comentários omitidos):

```wgsl
struct WaterParams {
    shallow_color: vec4<f32>,
    deep_color: vec4<f32>,
    foam_color: vec4<f32>,
    sparkle_intensity: f32,
    _pad: vec3<f32>,
}
@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> water_params: WaterParams;
```

```text
campo               tipo   alinhamento  offset   tamanho
shallow_color       vec4   16           0        16
deep_color          vec4   16           16       16
foam_color          vec4   16           32       16
sparkle_intensity   f32    4            48       4
_pad                vec3   16           64 (!)   12      → struct = 80 bytes (sem _pad: 64)
```

Em WGSL `vec3<f32>` alinha em 16, então `_pad` **não** preenche o buraco depois do `f32`: ele pula
para 64 e aumenta o uniform. Em HLSL (`cbuffer`), um `float3` pode começar no meio de um registro
de 16 bytes se não cruzar a borda, e ficaria em 52 (total 64). O campo existe só para manter as
duas declarações idênticas; funciona, mas não economiza nada. `TerrainParams`
(`vec2, f32, f32, vec4`) tem 32 bytes e `WindParams` (4 × `f32`) tem 16.

Quem escreve os uniforms: os valores nascem em `create_shared_materials`/`create_terrain_material`.
`update_lighting` reescreve `dapple_strength`, `sun_warmth` e `sparkle_intensity` quando a chave de
iluminação muda (a cada 2 minutos de jogo, [08](08-RENDERING-PIPELINE.md), seção 6).

## 3. `wind_foliage.wesl`: deslocar vértices (vertex shader)

O corpo é uma cópia do vertex shader padrão do Bevy, sem skinning e sem morph, mais seis linhas.
`wind_foliage.wesl`, `vertex` (comentários omitidos):

```wgsl
    let h_factor = clamp((vertex.position.y - wind.anchor_y) / max(wind.height_scale, 0.05), 0.0, 1.5);
    let bend = h_factor * h_factor;
    let t = globals.time * wind.speed;
    let phase = world_pos.x * 0.65 + world_pos.z * 0.45;
    let gust = sin(t + phase) * 0.7 + sin(t * 2.1 + phase * 1.7) * 0.3;
    world_pos.x += gust * wind.strength * bend;
    world_pos.z += cos(t * 0.85 + phase) * wind.strength * 0.42 * bend;
```

```text
h_factor = clamp((y_local − anchor_y) / max(height_scale, 0.05), 0, 1.5)
           y_local: altura do vértice no espaço da malha (unidades de mundo). 0 na âncora, 1 a
           height_scale acima, teto 1,5. Abaixo da âncora (tronco, pé do sprite) = 0: não mexe.
bend     = h_factor²     0..2,25. Perfil de haste presa embaixo: a base quase parada, o topo solto.
t        = time·speed    radianos. speed em rad/s; período da onda principal = 2π/speed
                         (copa 1,55 → 4,1 s; prado 2,15 → 2,9 s; plantas 2,1 → 3,0 s).
phase    = 0,65·X + 0,45·Z   radianos por tile. Plantas vizinhas quase em fase, distantes não:
                         a crista anda para −(0,65; 0,45), noroeste, a speed/0,79 tiles/s
                         (|(0,65; 0,45)| ≈ 0,79; copa ≈ 1,96 tile/s), comprimento ≈ 8 tiles.
gust     = 0,7·sin(t + φ) + 0,3·sin(2,1t + 1,7φ)   |gust| ≤ 1. A segunda senoide, com razão 2,1
                         (não inteira), quebra a repetição: parece rajada.
ΔX       = gust·strength·bend          deslocamento horizontal na tela (tiles)
ΔZ       = cos(0,85t + φ)·strength·0,42·bend    profundidade; o topo faz uma órbita achatada
```

Com a copa (`strength 0,085`), o teto é 2,25 × 0,085 ≈ 0,19 tile, se a malha subir o bastante.
Três consequências que o código deixa ver:

* **A normal não acompanha** o deslocamento: a luz é a da malha parada (diferença pequena para
  0,2 tile).
* **A sombra fica parada.** `WindExtension` não define `prepass_vertex_shader`, e os mapas de
  sombra usam a pipeline de prepass com o vertex padrão (deduzido do código do Bevy, não
  observado).
* **`globals.time` volta a 0 a cada hora** (`elapsed_secs_wrapped` em `bevy_render`): a fase de
  todas as plantas salta uma vez por hora. Em troca, o `f32` nunca passa de 3600 e não perde
  precisão.

## 4. `water.wesl`: cor, espuma, brilho e normal (fragment shader)

A malha da água (`build_water_mesh`) fica em `Y = −0.13`, em quadrados de 0,25 tile, e grava na
`uv.x` a profundidade relativa: `shore_distance / 1.6`, limitada a 0..1 (1 a partir de 1,6 tile da
margem). O ruído é *value noise*: `hash21` (o "Hash without Sine" de Dave Hoskins, constantes
`.1031` e `33.33`) nos cantos de uma grade, interpolado com `u = f²(3 − 2f)`. `water.wesl`,
`fragment` (comentários omitidos):

```wgsl
    let w1 = wave_noise(wp * 2.6 + vec2<f32>(t * 0.42, -t * 0.28));
    let w2 = wave_noise(wp * 4.4 + vec2<f32>(-t * 0.31, t * 0.48));
    let combined = (w1 + w2) * 0.5;
    let depth_factor = clamp(in.uv.x, 0.0, 1.0);
    var water_col = mix(water_params.shallow_color.rgb, water_params.deep_color.rgb, smoothstep(0.08, 0.78, depth_factor));
    let shore_wave = sin(t * 2.4 + wp.x * 3.1 + wp.y * 2.7) * 0.035;
    let foam_mask = 1.0 - smoothstep(0.03, 0.14 + shore_wave, depth_factor);
    water_col = mix(water_col, water_params.foam_color.rgb, foam_mask * 0.82);
    let cell_spark = wave_noise(floor(wp * 10.0) + vec2<f32>(floor(t * 3.5) * 1.7, 0.0));
    let sparkle = smoothstep(0.86, 0.98, combined * 0.65 + cell_spark * 0.42) * water_params.sparkle_intensity;
    water_col += vec3<f32>(sparkle * 0.75, sparkle * 0.85, sparkle * 0.95);
    let nx = (w1 - 0.5) * 0.26;
    let nz = (w2 - 0.5) * 0.26;
    pbr_input.N = normalize(vec3<f32>(nx, 1.0, nz));
    pbr_input.material.base_color = vec4<f32>(water_col, mix(0.82, 0.94, depth_factor));
    pbr_input.material.perceptual_roughness = 0.14;
    pbr_input.material.reflectance = vec3<f32>(0.62);
```

```text
wp = (X, Z) do fragmento, em tiles;  t = globals.time em s
w1, w2      duas camadas de ruído (células de 1/2,6 e 1/4,4 tile) que deslizam em direções
            diferentes (0,42; −0,28) e (−0,31; 0,48) células/s: a superfície "anda" sem repetir.
cor         mix(raso, fundo, smoothstep(0,08; 0,78; d)): turquesa na margem, azul no meio.
shore_wave  0,035·sin(2,4t + 3,1X + 2,7Z): a borda da espuma respira ±0,035 em d (≈ ±0,06 tile).
foam        1 − smoothstep(0,03; 0,14 + shore_wave; d): faixa branca de ~0,2 tile na margem,
            misturada a 82%.
cell_spark  ruído quantizado em células de 0,1 tile que muda 3,5 vezes por segundo (floor(3,5t)):
            o brilho "pisca" em degraus, como reflexos de pixel art, não desliza.
sparkle     smoothstep(0,86; 0,98; 0,65·combined + 0,42·cell) · intensidade: só os picos raros
            acendem; somado em (0,75; 0,85; 0,95), branco-azulado.
N           normalize((w1−½)·0,26; 1; (w2−½)·0,26): inclina a normal até ~7,4° por eixo
            (atan 0,13). A luz especular tremula sem nenhuma geometria se mover.
alfa        mix(0,82; 0,94; d): mais transparente na margem (vê-se o fundo do lago).
rugosidade 0,14 e refletância 0,62: superfície lisa e brilhante.
```

Depois vem o que todo fragment estendido do projeto faz: `apply_pbr_lighting(pbr_input)` (sol,
sombras, luzes pontuais, ambiente) e `main_pass_post_lighting_processing`. A câmera não é HDR,
então o Bevy compila com `TONEMAP_IN_SHADER`, e essa função aplica neblina, tonemapping com o
`ColorGrading` da câmera, *deband dither* e alfa pré-multiplicado
(`bevy_pbr/src/render/pbr_functions.wesl`). Um fragment próprio que pule essa chamada fica fora do
color grading da hora do dia.

## 5. `terrain.wesl`: o chão a partir de uma textura de controle

O terreno é uma malha só por mapa. Quem diz o que pintar onde é a **textura de splat**
(`build_splat_bytes`, um texel RGBA por tile, `Rgba8Unorm` com filtro linear e `ClampToEdge`):

```text
canal R  superfície: 0 grama · 128 terra (e areia junto à água, frente das portas) · 140 capacho
         · 150 entrada de caverna · 200 penhasco · 235 água · 255 calçamento/fonte/caminho
canal G  255 = solo arado;  canal B  255 = regado
```

O shader lê a textura de dois jeitos. `terrain.wesl`, `fragment`:

```wgsl
    let warp = (vec2<f32>(value_noise(wp * 2.3), value_noise(wp * 2.3 + vec2<f32>(17.1, 9.4))) - 0.5) * 0.24;
    let warped_uv = clamp((wp + warp) / terrain_params.map_size, vec2<f32>(0.001), vec2<f32>(0.999));
    let splat_soft = textureSample(splat_tex, splat_sampler, warped_uv);
    let tile_center_uv = (floor(wp) + vec2<f32>(0.5)) / terrain_params.map_size;
    let splat_tile = textureSampleLevel(splat_tex, splat_sampler, tile_center_uv, 0.0);
```

* **`splat_soft`** usa a posição deslocada por um *domain warp* de ±0,12 tile e o filtro linear
  entre texels vizinhos: a borda entre grama e estrada fica macia e ondulada, não um degrau.
* **`splat_tile`** amostra o centro exato do texel (`floor(wp) + 0.5`), onde o filtro linear
  devolve o valor puro. Arado e regado são decisões **por tile**, como na simulação.

A seguir, cada camada, na ordem do shader:

```text
GRAMA     n_broad = noise(0,45·wp)   manchas de ~2 tiles;  n_fine = noise(3,8·wp)
          cor = mix(fria, média, smoothstep(.25,.72,n_broad)); mix(…, quente, smoothstep(.48,.88,n_fine)·.65)
          grão = hash(floor(16·wp))·0,045 − 0,022   um valor por 1/16 de tile = 1 pixel da
                 simulação: o chão tem a "textura" da pixel art do 2D
          cor *= grass_tint.rgb       estação (season_grass_tint): verão (1,10; 1,02; 0,80),
                                      outono (1,55; 0,92; 0,52), inverno (1,85; 0,62; 1,0)
ESTRADA   road  = smoothstep(.16,.44,R)·(1 − smoothstep(.68,.88,R))   ≈1 para R = 128/255
          stone = smoothstep(.70,.92,R)                              ≈1 para R = 255
          borda = road·(1 − road)·4   máximo 1 no meio da transição: um anel escuro a 35%
          pedrisco = step(.84, hash(floor(12·wp)))   ~16% das células de 1/12 tile mais claras
CANTEIRO  só se splat_tile.g > 0,5; local = fract(wp) (posição dentro do tile, 0..1)
          bed  = smoothstep(.03,.11, dist_borda + clamp(soft.g − .55, 0, .45)·.35)   moldura de grama
          sulco = sin(local.y·6π)      três sulcos por tile; clareia/escurece a terra
          N = normalize(0, 1, cos(6π·local.y)·0,34·bed)   a derivada do seno: relevo falso
NEVE      grass_tint.w·(1 − 0,6·stone)·open_ground·smoothstep(.15,.55, noise(1,7·wp) + .35)
          w = 0,72 só no inverno; open_ground = 1 − bed (não neva no canteiro)
NUVENS    cloud_uv = 0,085·wp + time·(0,018; 0,011);  dapple = smoothstep(.32,.74, noise(cloud_uv))
          brilho = mix(0,90; 1,08; dapple)·força + (1 − força)   ±10% em manchas de ~12 tiles
          que andam ≈ 0,21 tile/s para −X e ≈ 0,13 tile/s para −Z
BORDA     a menos de 0,2 tile da beira do mapa: mistura 55% de um verde de colina (um `if` duro)
```

O canteiro molhado muda também o material, não só a cor. `terrain.wesl` (dentro do `if`):

```wgsl
        let is_wet = clamp(mix(splat_tile.b, splat_soft.b, 0.25), 0.0, 1.0);
        let dry_soil = mix(vec3<f32>(0.29, 0.165, 0.092), vec3<f32>(0.44, 0.265, 0.145), furrow_wave * 0.5 + 0.5);
        let wet_soil = mix(vec3<f32>(0.042, 0.024, 0.015), vec3<f32>(0.092, 0.054, 0.033), furrow_wave * 0.5 + 0.5);
        let soil_col = mix(dry_soil, wet_soil, smoothstep(0.20, 0.80, is_wet));
        col = mix(col, soil_col, bed_mask);
        open_ground = 1.0 - bed_mask;
        roughness = mix(roughness, mix(0.88, 0.22, is_wet), bed_mask);
```

A terra regada fica quase preta e a rugosidade cai de 0,88 para 0,22: o sol passa a fazer um
brilho especular, que é o que o olho lê como "molhado". Detalhes honestos:
`map_uv` é calculado e não é usado, e `sun_warmth` está na struct e é escrito pela iluminação,
mas o shader não o lê (o próprio comentário de `TerrainParams` em `materials.rs` diz isso).

## 6. Equivalências

| Fazendinha (WGSL/Bevy) | HLSL / Unreal / Unity |
|---|---|
| `vec3<f32>`, `mix`, `fract`, `smoothstep` | `float3`, `lerp`, `frac`, `smoothstep` |
| `var<uniform>` em `@group(3) @binding(100)` | `cbuffer` em `register(b100, space3)` |
| `textureSample(t, s, uv)` / `textureSampleLevel(.., 0.0)` | `t.Sample(s, uv)` / `t.SampleLevel(s, uv, 0)` |
| `@builtin(front_facing)`, `out.position` | `SV_IsFrontFace`, `SV_Position` |
| vento por vértice | *World Position Offset* (Unreal, nó `SimpleGrassWind`); *Vertex Position* no Shader Graph |
| splat RGBA + máscaras | *Landscape Layer Blend* com weightmap (Unreal); splatmap do Terrain (Unity) |
| ruído com `+ t·velocidade` | nó *Panner* sobre uma textura de ruído |
| `ExtendedMaterial` | *Material Function* sobre o material padrão; *Custom Function* no Shader Graph |

Atenção a duas diferenças de WGSL: matrizes são indexadas por **coluna** (`world_from_local[3]` é
a translação), e `textureSample` só pode ser chamado em fluxo de controle uniforme (aqui as duas
amostras do splat ficam antes do `if` do canteiro, então a regra é respeitada).

## 7. Desktop × WebGPU: o que dá para verificar no código

* **O mesmo texto nas duas plataformas.** `Cargo.toml` liga a feature `webgpu` do Bevy só em
  `wasm32`. No desktop, o wgpu usa Vulkan/DX12. Os `.wesl` não têm nenhuma condição de plataforma:
  os `@if(...)` dependem dos atributos da malha e de definições do Bevy
  (`VISIBILITY_RANGE_DITHER`), nunca do sistema.
* **Nada para baixar.** `include_str!` põe os shaders dentro do `.wasm`, e o navegador não faz
  requisição de shader.
* **O perfil gráfico muda quantidades, não shaders.** Cascatas, resolução de sombra, tufos de
  grama e gotas de chuva ([08](08-RENDERING-PIPELINE.md), seção 7). `?profile=desktop` e
  `--profile web` trocam o perfil para comparar.
* **Compilação.** As pipelines são criadas na primeira vez que são usadas. No navegador isso
  acontece dentro do quadro: 42 pipelines e um painel de 7,8 s contra 59 pipelines e 1,2–1,42 s
  no desktop ([PERFORMANCE](../hd2d-full-world/PERFORMANCE.md), "Pré-aquecimento de shaders").
* **Um aviso conhecido.** No console do navegador aparece um aviso de import de
  `wind_foliage.wesl`, sem efeito visível (TEST_REPORT, citado no cabeçalho do próprio shader).
* **Tudo é `f32`.** Não há `f16` nem extensões opcionais do WebGPU.

## Armadilhas e decisões

* **Os valores do material base podem ser ignorados.** A água declara `perceptual_roughness: 0.12`
  e `reflectance: 0.65` no `StandardMaterial`, mas o shader sobrescreve com 0,14 e 0,62. Ajuste no
  `.wesl`, não no Rust.
* **Struct Rust e struct WGSL andam juntas.** Mudar a ordem ou o tipo de um campo só de um lado
  embaralha os bytes sem erro de compilação. O resultado são cores ou valores errados na tela.
* **Trocar só o vertex desacopla a sombra.** Vale para qualquer deformação futura (ondas no
  terreno, plantas pisadas).
* **`textureSampleLevel` no centro do texel** é o truque para ler dados "por tile" de uma textura
  com filtro linear, sem criar uma segunda textura com filtro *nearest*.
* **Sem bloom e sem HDR** (D-25 em [DECISIONS](../hd2d-full-world/DECISIONS.md)): o brilho das
  janelas e da água é cor e especular, não pós-processamento.
* **Arte gerada por código** ([ADR 0008](../adr/0008-arte-e-audio-gerados-por-codigo.md)): o
  terreno não usa nenhuma textura de grama; tudo é ruído e mistura.

## Exercícios (opcionais)

Todos exigem recompilar, porque os shaders são embutidos com `include_str!`.

1. **Vento em uníssono.** Em `wind_foliage.wesl`, troque `world_pos.x * 0.65 + world_pos.z * 0.45`
   por `0.0`. Todas as plantas balançam juntas, como um bloco, e a onda pelo campo some.
   Desfaça.
2. **Espuma larga.** Em `water.wesl`, troque `0.14 + shore_wave` por `0.40 + shore_wave`. A faixa
   branca da margem fica cerca de três vezes mais larga. Desfaça.
3. **Dois sulcos.** Em `terrain.wesl`, troque as duas ocorrências de `18.849556` (6π) por
   `12.566371` (4π). Cada tile arado passa a ter dois sulcos, e o relevo acompanha. Desfaça.
4. **Inverno sem neve.** Em `materials.rs:season_grass_tint`, troque o `0.72` do inverno por `0.0`.
   A grama fica com o tom de inverno, sem manchas brancas. Desfaça.
5. **Fora do color grading.** Em `terrain.wesl`, comente a linha
   `out.color = main_pass_post_lighting_processing(pbr_input, out.color);`. O chão deixa de passar
   pelo tonemapping e pelo `ColorGrading` da câmera, e deve destoar do resto da cena,
   principalmente ao entardecer. Desfaça.

## Próxima leitura

* [11-PROCEDURAL-GENERATION](11-PROCEDURAL-GENERATION.md), seção 4: o value noise e o domain warp
  vistos como geração procedural.
* [07-ANIMATION](07-ANIMATION.md): o vento no contexto das outras animações.
* [12-MEMORY-AND-PERFORMANCE](12-MEMORY-AND-PERFORMANCE.md).
* [VISUAL_UPGRADE](../hd2d-full-world/VISUAL_UPGRADE.md) e
  [ART_DIRECTION](../hd2d-full-world/ART_DIRECTION.md): as metas visuais que esses números servem.
