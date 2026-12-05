// =================================================================================================
// terrain.wesl: chão pintado à mão dos mapas externos (Fazenda, Vila e Montanha)
// =================================================================================================
//
// O QUE SE VÊ NA TELA
// Um prado com variação de verde em duas escalas e granulação do tamanho de um pixel do jogo 2D;
// estradas de terra com seixos e uma borda escura onde encontram a grama; pedra/calçamento em
// praças, margens e fundo de água; canteiros arados com 3 sulcos por tile (escuros e brilhantes
// quando regados); neve no inverno; manchas de sombra de nuvem passando devagar; e, fora do
// retângulo jogável, um tom de colina.
//
// ESTÁGIO DO PIPELINE
// Só FRAGMENT shader; o vertex é o padrão do Bevy. A malha vem de
// `scene/ground.rs::build_terrain_mesh`: uma grade de 0,5 tile que cobre o mapa mais uma margem
// de 14 a 16 tiles, com relevo só fora das áreas andáveis (que ficam em Y = 0). O shader ignora o
// `uv` da malha e trabalha com a posição no mundo: 1 unidade = 1 tile, então `floor(wp)` é o tile
// e `fract(wp)` a posição dentro dele.
//
// COMO ENTRA NO BEVY
// `TerrainMaterial = ExtendedMaterial<StandardMaterial, TerrainExtension>` (materials.rs), um
// material por mapa externo, criado em `create_terrain_material` com a sua própria textura de
// splat. `TerrainExtension::fragment_shader()` aponta para este arquivo (handle
// `TERRAIN_SHADER_HANDLE`, texto embutido com `include_str!`). O material base é opaco, branco,
// rugosidade 0,88 e reflectância 0,22; o shader recalcula cor, rugosidade, reflectância e (nos
// canteiros) a normal.
//
// BINDINGS (grupo 3 = material; o derive `AsBindGroup` gera o layout a partir dos atributos)
//   @binding(100) `terrain_params: TerrainParams` <- campo `#[uniform(100)] params`;
//   @binding(101) `splat_tex: texture_2d<f32>`    <- campo `#[texture(101)] splat_tex`;
//   @binding(102) `splat_sampler: sampler`        <- `#[sampler(102)]` no mesmo campo;
//   @group(0) @binding(11) `globals` (view do Bevy): o tempo, para as nuvens.
// Em HLSL seriam `cbuffer : register(b100, space3)`, `Texture2D : register(t101, space3)` e
// `SamplerState : register(s102, space3)`; em Vulkan, set 3, bindings 100 a 102. No Unreal, o
// equivalente é um Material Instance com parâmetros escalares/vetoriais e um Texture Sample de
// uma weightmap, como as camadas de um Landscape.
//
// A TEXTURA DE SPLAT ("splat map", mapa de mistura): `build_splat_bytes` (materials.rs)
// Um texel por tile; formato `Rgba8Unorm`, ou seja, DADOS e não cor: sem conversão sRGB, 128
// chega como 128/255 ~ 0,502. O amostrador é linear, `ClampToEdge`, e a imagem tem um só nível
// de mip.
//   R = superfície: 0 grama; 128 (~0,50) terra (estrada, placa, margem de água, frente de porta,
//       trechos fixos da Fazenda); 140 tapete de porta; 150 entrada de caverna; 200 penhasco;
//       235 (~0,92) água; 255 (1,0) pedra (calçamento, fonte, mosaico, jardineira, caminho de
//       decoração);
//   G = solo arado (0 ou 255) e B = solo regado (0 ou 255), só na Fazenda;
//   A = 255 (não usado).
// `sync_splat` (actors.rs) regrava os bytes quando os canteiros mudam, respeitando o portão de
// impacto (`ImpactGate`): o solo só muda na tela no quadro de impacto da enxada ou do regador.
//
// O QUE É HERDADO DO PBR PADRÃO
// A estrutura é a do fragment padrão do Bevy (`bevy_pbr::render::pbr`): `PbrInput` do
// StandardMaterial -> (aqui: a pintura do chão) -> `alpha_discard` -> iluminação PBR, ou cor
// direta se o material for "unlit" -> `main_pass_post_lighting_processing` (neblina, tonemapping
// no shader quando ativo). Ficaram de fora os desvios do padrão para decals, deferred e OIT.
//
// ESPAÇO DE COR
// Todas as cores escritas aqui são RGB LINEAR; a iluminação trabalha em linear.
//
// DESKTOP x WEBGPU
// O mesmo texto roda nas duas plataformas. Pontos do código que importam para isso:
// * `textureSample` (mip escolhido por derivadas de tela implícitas) só pode ser chamado em fluxo
//   de controle uniforme no WGSL; aqui ele está antes de qualquer `if`, e dentro do `if` dos
//   canteiros não há amostragem nem derivadas (só aritmética sobre valores já lidos);
// * a leitura exata por tile usa `textureSampleLevel(.., 0.0)`, que não depende de derivadas;
// * o ruído é "hash without sine" (só `f32`, sem `sin`), e `globals.time` volta a 0 a cada
//   3600 s (Bevy: `Time::elapsed_secs_wrapped()`), então as nuvens saltam uma vez por hora.
//
// GLOSSÁRIO WGSL -> HLSL
// `vec2<f32>` ~ `float2`; `mix` ~ `lerp`; `fract` ~ `frac`; `textureSample(t, s, uv)` ~
// `t.Sample(s, uv)`; `textureSampleLevel(t, s, uv, 0.0)` ~ `t.SampleLevel(s, uv, 0)`;
// `step`, `smoothstep`, `clamp`, `floor`, `normalize` têm o mesmo nome. No Unreal: `Lerp`,
// `Frac`, `Floor`, `SmoothStep`, `Noise`, `Absolute World Position`, `Time`.
//
// ORDEM DE LEITURA SUGERIDA
// `TerrainParams` -> `hash21`/`value_noise` -> `fragment`, que segue as camadas de cima para baixo:
// splat -> grama -> terra/pedra -> canteiros -> neve -> nuvens -> borda do mapa -> PBR.

import bevy_pbr::render::{
    forward_io::{VertexOutput, FragmentOutput},
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::{alpha_discard, apply_pbr_lighting, main_pass_post_lighting_processing},
    pbr_types::STANDARD_MATERIAL_FLAGS_UNLIT_BIT,
    mesh_view_bindings::globals,
};

// Parâmetros do terreno (o uniform do binding 100), espelho de `TerrainParams` em materials.rs
// (`#[derive(ShaderType)]`: mesmos campos, tipos e ordem).
// Layout WGSL: `map_size` nos bytes 0..8, os dois `f32` em 8 e 12, `grass_tint` em 16; 32 bytes.
struct TerrainParams {
    // Tamanho do mapa em tiles (largura, altura), de `Game::map_dims`. Converte a posição no
    // mundo em UV da textura de splat: uv = wp / map_size.
    map_size: vec2<f32>,
    // Escrito pelo Rust (1,0 na criação; `1 - 0,5 * noite` em lighting.rs), mas não é lido por
    // este shader.
    sun_warmth: f32,
    // 0..1: quanto as manchas de nuvem modulam o chão. Vem dos keyframes do dia em lighting.rs
    // (0,10 de madrugada a 0,90 perto do meio-dia; x0,3 na chuva). 0 desliga o efeito.
    dapple_strength: f32,
    // rgb: multiplicador sazonal da paleta da grama; w: cobertura de neve (0 fora do inverno,
    // 0,72 no inverno). Vem de `season_grass_tint`.
    grass_tint: vec4<f32>,
}

// Uniform, textura e amostrador do material: grupo 3, bindings 100 a 102.
@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> terrain_params: TerrainParams;
// Textura de splat: `texture_2d<f32>` = textura 2D de amostras em ponto flutuante filtráveis
// (o `Rgba8Unorm` é normalizado para 0..1 na leitura).
@group(constants::MATERIAL_BIND_GROUP) @binding(101) var splat_tex: texture_2d<f32>;
// Amostrador: filtro linear, `ClampToEdge` (fora de 0..1 repete o texel da borda).
@group(constants::MATERIAL_BIND_GROUP) @binding(102) var splat_sampler: sampler;

// Hash pseudoaleatório de 2 entradas para 1 saída, resultado em [0, 1). Cópia idêntica do de
// `water.wesl` ("hash without sine" de Dave Hoskins: só multiplicação, soma e `fract`):
//   1. `fract(p.xyx * 0.1031)` espalha as coordenadas em [0,1)^3;
//   2. `p3 += dot(p3, p3.yzx + 33.33)` mistura os canais;
//   3. `fract((x + y) * z)` dobra de volta para [0, 1).
// Determinístico: o mesmo `p` dá sempre o mesmo valor, então o desenho fica preso ao mundo.
fn hash21(p: vec2<f32>) -> f32 {
    var p3 = fract(vec3<f32>(p.xyx) * 0.1031);
    p3 += dot(p3, p3.yzx + 33.33);
    return fract((p3.x + p3.y) * p3.z);
}

// Value noise 2D, resultado em [0, 1], contínuo, com manchas de ~1 unidade de `p`.
// `a`, `b`, `c`, `d` são os valores aleatórios dos 4 cantos da célula inteira `i`; `u` é a curva
// de Hermite f^2(3 - 2f) (a de `smoothstep`), com derivada 0 nas bordas da célula para esconder a
// grade; os três `mix` fazem a interpolação bilinear suavizada. Igual a `wave_noise` de
// `water.wesl`. Custo: 4 hashes por chamada. Unreal: nó Noise com a função "Value".
fn value_noise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let a = hash21(i);
    let b = hash21(i + vec2<f32>(1.0, 0.0));
    let c = hash21(i + vec2<f32>(0.0, 1.0));
    let d = hash21(i + vec2<f32>(1.0, 1.0));
    return mix(mix(a, b, u.x), mix(c, d, u.x), u.y);
}

// Fragment shader do terreno: pinta o chão de cada pixel a partir da posição no mundo e da
// textura de splat, e entrega cor, rugosidade, reflectância e normal à iluminação PBR.
//
// Algoritmo (camadas, cada uma misturada por cima da anterior):
//   1. duas leituras do splat: uma suave e distorcida (`splat_soft`) para transições orgânicas e
//      uma exata no centro do tile (`splat_tile`) para canteiros com borda nítida;
//   2. grama: duas escalas de ruído + granulação por pixel da simulação + tinta da estação;
//   3. terra (estrada, margem) e pedra, pelas máscaras do canal R;
//   4. canteiros (canal G): solo seco ou molhado (canal B), 3 sulcos por tile, normal ondulada;
//   5. neve (inverno), fora do solo arado;
//   6. manchas de nuvem que andam com o tempo;
//   7. tom de colina fora do retângulo jogável;
//   8. iluminação PBR.
// Custo por pixel: 2 leituras de textura, 8 chamadas de `value_noise` (32 hashes) e 2 hashes
// avulsos (granulação e seixos).
//
// `is_front`: `@builtin(front_facing)` (~ `SV_IsFrontFace`), repassado ao Bevy.
@fragment
fn fragment(
    in: VertexOutput,
    @builtin(front_facing) is_front: bool,
) -> FragmentOutput {
    var pbr_input = pbr_input_from_standard_material(in, is_front);

    // Posição no plano do chão, em tiles. Pelo swizzle `.xz`, `wp.x` é o X do mundo (leste) e
    // `wp.y` é o Z do mundo (sul): o mesmo eixo do `ty` da simulação.
    let wp = in.world_position.xz;
    // UV do splat sem distorção, presa a 0,001..0,999. Não é usada depois (sobra de código).
    let map_uv = clamp(wp / terrain_params.map_size, vec2<f32>(0.001), vec2<f32>(0.999));

    // Domain warp orgânico, para transições suaves de grama para caminho, como pintadas à mão.
    // "Domain warp" distorce a COORDENADA de leitura em vez da imagem: duas amostras de ruído
    // independentes (a segunda deslocada por (17,1; 9,4) para não se correlacionar com a primeira)
    // formam um vetor em [-0,12; +0,12] tile (escala 2,3 -> ondulação de ~0,43 tile). Lendo o
    // splat em `wp + warp`, as bordas entre grama e terra deixam de ser as rampas retas da
    // filtragem bilinear e viram contornos irregulares.
    let warp = (vec2<f32>(value_noise(wp * 2.3), value_noise(wp * 2.3 + vec2<f32>(17.1, 9.4))) - 0.5) * 0.24;
    // UV distorcida, presa ao interior da textura (fora do mapa, na margem da malha, repete a
    // borda do splat).
    let warped_uv = clamp((wp + warp) / terrain_params.map_size, vec2<f32>(0.001), vec2<f32>(0.999));
    // Leitura filtrada (bilinear entre os 4 texels vizinhos): valores intermediários nas bordas
    // entre superfícies, por isso "soft". Fica em fluxo uniforme, antes de qualquer `if`.
    let splat_soft = textureSample(splat_tex, splat_sampler, warped_uv);

    // Leitura exata do tile, para alinhar os canteiros com precisão.
    // (floor(wp) + 0,5) / map_size é o centro do texel deste tile; lendo exatamente no centro, o
    // filtro linear dá peso zero aos vizinhos e devolve o valor puro do texel, como um "nearest"
    // sem precisar de outro amostrador. `textureSampleLevel(.., 0.0)` fixa o mip 0 e dispensa
    // derivadas: o `floor` faz a coordenada saltar na borda do tile, e derivadas implícitas nesses
    // saltos seriam enormes (como a textura só tem o mip 0, o resultado é o mesmo; a forma
    // explícita não depende disso).
    let tile_center_uv = (floor(wp) + vec2<f32>(0.5)) / terrain_params.map_size;
    let splat_tile = textureSampleLevel(splat_tex, splat_sampler, tile_center_uv, 0.0);

    // Paleta de grama de prado ensolarado (RGB linear, viva e natural, no estilo de Animal
    // Crossing: New Horizons).
    // `n_broad`: escala 0,45 -> manchas grandes de ~2,2 tiles (variação de tom ao longe).
    let n_broad = value_noise(wp * 0.45);
    // `n_fine`: escala 3,8 -> manchas pequenas de ~0,26 tile (toques de luz).
    let n_fine = value_noise(wp * 3.8);
    // Granulação: um valor aleatório por célula de 1/16 de tile, ou seja, por PIXEL da simulação
    // (16 px por tile), em [-0,022; +0,023]. Dá a textura de pixel-art alinhada à grade do jogo 2D.
    let texel_grain = hash21(floor(wp * 16.0)) * 0.045 - 0.022;

    // Três verdes (frio, médio, quente) em RGB linear.
    let grass_cool = vec3<f32>(0.095, 0.340, 0.105);
    let grass_mid  = vec3<f32>(0.145, 0.445, 0.120);
    let grass_warm = vec3<f32>(0.245, 0.545, 0.145);
    // Manchas grandes entre o verde frio e o médio...
    var col = mix(grass_cool, grass_mid, smoothstep(0.25, 0.72, n_broad));
    // ...toques pequenos de verde quente (no máximo 65%)...
    col = mix(col, grass_warm, smoothstep(0.48, 0.88, n_fine) * 0.65);
    // ...a granulação, mais forte no verde (pesos 0,5 / 1 / 0,3 em R / G / B)...
    col += vec3<f32>(texel_grain * 0.5, texel_grain, texel_grain * 0.3);
    // ...e a tinta da estação (no outono e no inverno a grama puxa para palha).
    col *= terrain_params.grass_tint.rgb;

    // Rugosidade PBR (0 = espelho, 1 = fosco): grama bem fosca.
    var roughness = 0.88;

    // Mistura da estrada de terra e da margem arenosa (splat_soft.r: 0 = grama, 0,5 = estrada,
    // 1,0 = pedra/margem).
    // `road_mask` é uma "janela": sobe entre 0,16 e 0,44 e desce entre 0,68 e 0,88, então vale 1
    // para terra (~0,50) e 0 para grama (0) e para pedra/água (>= 0,92). Valores do meio, como o
    // penhasco (~0,78), misturam um pouco de terra e de pedra.
    let road_mask = smoothstep(0.16, 0.44, splat_soft.r) * (1.0 - smoothstep(0.68, 0.88, splat_soft.r));
    // `stone_mask`: 1 para pedra (1,0) e para o fundo sob a água (~0,92).
    let stone_mask = smoothstep(0.70, 0.92, splat_soft.r);

    // Dois tons de terra (claro e quente).
    let dirt_light = vec3<f32>(0.52, 0.34, 0.185);
    let dirt_warm  = vec3<f32>(0.40, 0.245, 0.130);
    // Seixos: `step` (0 ou 1, borda dura, sem degradê) liga ~16% das células de 1/12 de tile.
    let pebble = step(0.84, hash21(floor(wp * 12.0)));
    // Terra variando entre os dois tons em manchas de ~0,36 tile...
    var dirt_col = mix(dirt_warm, dirt_light, value_noise(wp * 2.8));
    // ...e os seixos clareando 35% em direção a um bege.
    dirt_col = mix(dirt_col, vec3<f32>(0.58, 0.46, 0.34), pebble * 0.35);
    // Acabamento mais escuro, de grama pisada, exatamente onde a terra encontra o prado.
    // `road_mask * (1 - road_mask) * 4` é uma parábola: 0 quando a máscara é 0 ou 1 e 1 quando ela
    // vale 0,5, ou seja, só existe na faixa de transição. Escurece até 35% para um oliva escuro.
    let edge_ring = road_mask * (1.0 - road_mask) * 4.0;
    dirt_col = mix(dirt_col, vec3<f32>(0.24, 0.22, 0.11), edge_ring * 0.35);

    // Aplica a terra sobre a grama; terra um pouco mais fosca (0,92).
    col = mix(col, dirt_col, road_mask);
    roughness = mix(roughness, 0.92, road_mask);

    // Caminho de pedra / seixos da margem: cinzas variando em manchas de ~0,18 tile.
    let cobble = mix(vec3<f32>(0.36, 0.39, 0.41), vec3<f32>(0.52, 0.54, 0.53), value_noise(wp * 5.5));
    col = mix(col, cobble, stone_mask);

    // Canteiros arados e regados (alinhados exatamente ao tile, com borda de grama macia).
    // `open_ground` é a fração deste pixel que NÃO é solo: a borda de grama em volta do canteiro.
    // Vale 1 fora dos canteiros; a neve usa isso para não cair sobre a terra arada.
    var open_ground = 1.0;
    // Tile arado (G = 255 -> 1,0). O teste usa o valor exato do tile, então o canteiro começa e
    // termina na borda do tile. Este `if` depende do pixel (fluxo não uniforme): por isso nada
    // aqui dentro amostra textura.
    if splat_tile.g > 0.5 {
        // Posição dentro do tile, 0..1 em X e em Z (`local.y` é o Z).
        let local = fract(wp);
        // Distância até a borda mais próxima do tile: 0 na borda, 0,5 no centro.
        let edge_dist = min(min(local.x, 1.0 - local.x), min(local.y, 1.0 - local.y));
        // Consciência dos vizinhos via `splat_soft.g`, para canteiros vizinhos se unirem sem
        // emenda. Isolado, o canteiro tem uma borda de grama de 0,03 a 0,11 tile (`smoothstep`).
        // Numa borda compartilhada com outro tile arado, o G filtrado fica perto de 1, e
        // (G - 0,55) * 0,35 soma até ~0,16 à distância: passa de 0,11, a máscara vale 1 até a
        // borda e os dois canteiros viram um só. Diante de grama, o G filtrado cai para ~0,5 e o
        // termo some.
        let bed_mask = smoothstep(0.03, 0.11, edge_dist + clamp(splat_soft.g - 0.55, 0.0, 0.45) * 0.35);

        // 18,849556 = 6*pi: três períodos completos de seno por tile ao longo de Z, ou seja, 3
        // sulcos nítidos que correm na horizontal da tela (ao longo de X). Como sin(0) = sin(6*pi)
        // = 0, o padrão continua sem quebra de um tile para o vizinho.
        let furrow_wave = sin(local.y * 18.849556); // 3 sulcos horizontais nítidos por tile
        // Umidade 0..1: 75% do valor exato do tile + 25% do valor filtrado (a água "vaza" um
        // pouco pela borda).
        let is_wet = clamp(mix(splat_tile.b, splat_soft.b, 0.25), 0.0, 1.0);

        // `furrow_wave * 0.5 + 0.5` remapeia -1..1 para 0..1: fundo do sulco escuro, crista clara.
        // Solo seco: marrom médio; solo molhado: quase preto (cerca de 1/7 do seco).
        let dry_soil = mix(vec3<f32>(0.29, 0.165, 0.092), vec3<f32>(0.44, 0.265, 0.145), furrow_wave * 0.5 + 0.5);
        let wet_soil = mix(vec3<f32>(0.042, 0.024, 0.015), vec3<f32>(0.092, 0.054, 0.033), furrow_wave * 0.5 + 0.5);
        let soil_col = mix(dry_soil, wet_soil, smoothstep(0.20, 0.80, is_wet));

        col = mix(col, soil_col, bed_mask);
        open_ground = 1.0 - bed_mask;
        // Solo seco fosco (0,88), molhado liso (0,22): o reflexo do sol acende na terra regada.
        roughness = mix(roughness, mix(0.88, 0.22, is_wet), bed_mask);

        // Normal do mundo perturbada, para cristas de sulco de verdade em 3D na luz do sol.
        // Inclina a normal em Z na proporção de cos(6*pi*z), que é (a menos de uma constante) a
        // derivada do padrão `sin` dos sulcos: é a normal de uma superfície ondulada, então um lado
        // de cada sulco clareia e o outro escurece, sem geometria nem textura de normal (bump
        // mapping procedural). Inclinação máxima atan(0,34) ~ 19 graus. Supõe chão plano (os
        // canteiros ficam em Y = 0) e some aos poucos junto com `bed_mask`.
        let n_perturb = normalize(vec3<f32>(0.0, 1.0, cos(local.y * 18.849556) * 0.34 * bed_mask));
        pbr_input.N = normalize(mix(pbr_input.N, n_perturb, bed_mask));
    }

    // Inverno: neve macia sobre a grama, as estradas e a borda de grama dos canteiros, nunca sobre
    // o solo arado.
    //   `grass_tint.w`              -> 0 fora do inverno, 0,72 no inverno (nunca branco total);
    //   `1 - stone_mask * 0.6`      -> pedra e fundo da água recebem só 40%;
    //   `open_ground`               -> zero sobre o solo arado;
    //   smoothstep(0,15; 0,55; ruído + 0,35) -> o ruído (escala 1,7, ~0,6 tile) vai de 0 a 1, então
    //                                  a soma satura em 1 a partir de 0,2: cobertura quase total
    //                                  com pequenas falhas onde o ruído é baixo.
    let snow = terrain_params.grass_tint.w * (1.0 - stone_mask * 0.6) * open_ground
        * smoothstep(0.15, 0.55, value_noise(wp * 1.7) + 0.35);
    // Branco levemente azulado e rugosidade de neve (0,62).
    col = mix(col, vec3<f32>(0.86, 0.90, 0.97), clamp(snow, 0.0, 1.0));
    roughness = mix(roughness, 0.62, clamp(snow, 0.0, 1.0));

    // Luz do sol suave, salpicada pelas nuvens que passam pelo vale.
    // Escala 0,085 -> manchas de ~12 tiles; deslocamento (0,018; 0,011) por segundo em unidades de
    // ruído -> as manchas andam ~0,21 tile/s para oeste (-X) e ~0,13 tile/s para o norte (-Z).
    let cloud_uv = wp * 0.085 + vec2<f32>(globals.time * 0.018, globals.time * 0.011);
    // Aumenta o contraste: abaixo de 0,32 sombra plena, acima de 0,74 sol pleno.
    let dapple = smoothstep(0.32, 0.74, value_noise(cloud_uv));
    // Fator de 0,90 (sombra de nuvem, -10%) a 1,08 (sol, +8%), aplicado na proporção de
    // `dapple_strength`: é mix(1, mix(0,90; 1,08; dapple), força) escrito à mão. Com força 0 o
    // fator é 1 (sem efeito).
    let sun_boost = mix(0.90, 1.08, dapple) * terrain_params.dapple_strength + (1.0 - terrain_params.dapple_strength);
    // Multiplica o albedo, não a luz: é uma sombra "pintada" no chão, não uma sombra real do sol.
    col *= sun_boost;

    // Fora do retângulo jogável do mapa (44x32 na Fazenda), mistura com o verde de colinas
    // pastoris ao longe. O teste começa 0,2 tile antes da borda e a mistura é constante (55%),
    // então a transição é um degrau de cor nessa linha, suavizado só pela proximidade dos tons.
    if wp.x < 0.2 || wp.y < 0.2 || wp.x > terrain_params.map_size.x - 0.2 || wp.y > terrain_params.map_size.y - 0.2 {
        let hill_tint = mix(vec3<f32>(0.11, 0.36, 0.13), vec3<f32>(0.19, 0.46, 0.17), n_broad);
        col = mix(col, hill_tint, 0.55);
    }

    // Grava o resultado no PbrInput: cor opaca (alfa 1), a rugosidade calculada e reflectância
    // 0,22 (na escala do Bevy, F0 = 0,16 * r^2 ~ 0,8%: chão quase sem brilho especular, a não ser
    // onde a rugosidade cai, como no solo molhado).
    pbr_input.material.base_color = vec4<f32>(col, 1.0);
    pbr_input.material.perceptual_roughness = roughness;
    pbr_input.material.reflectance = vec3<f32>(0.22);

    // Igual ao fragment padrão: material opaco força alfa 1; em `Mask`, descarta (`discard`) o
    // pixel abaixo do corte. O material do terreno é opaco, então na prática só fixa o alfa.
    pbr_input.material.base_color = alpha_discard(
        pbr_input.material.flags,
        pbr_input.material.alpha_cutoff,
        pbr_input.material.base_color
    );

    var out: FragmentOutput;
    // Teste de bit nas flags do material: sem a flag "unlit", aplica a iluminação PBR; com ela,
    // usa a cor crua (o terreno nunca é unlit; o desvio vem do shader padrão).
    if (pbr_input.material.flags & STANDARD_MATERIAL_FLAGS_UNLIT_BIT) == 0u {
        out.color = apply_pbr_lighting(pbr_input);
    } else {
        out.color = pbr_input.material.base_color;
    }
    // Neblina e tonemapping no shader (quando ativos), como no fragment padrão.
    out.color = main_pass_post_lighting_processing(pbr_input, out.color);
    return out;
}
