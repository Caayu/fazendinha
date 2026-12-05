// =================================================================================================
// water.wesl: superfície de água estilizada (lago da Fazenda, rio da Vila, nascente da Montanha)
// =================================================================================================
//
// O QUE SE VÊ NA TELA
// Água clara de nascente: turquesa perto da margem e azul no meio, uma faixa de espuma branca
// que avança e recua ao longo da margem, ondinhas deslizando em duas direções, brilhos de sol que
// cintilam e reflexos do céu e do sol que tremulam com as ondinhas.
//
// ESTÁGIO DO PIPELINE
// Só FRAGMENT shader (`@fragment fn fragment`), executado para cada pixel coberto pela malha. O
// vertex shader é o padrão do Bevy. A malha vem de `scene/ground.rs::build_water_mesh`:
// quadradinhos de 0,25 tile num plano em Y = -0,13, normal (0, 1, 0) e `uv.x` = profundidade
// normalizada (distância até a margem / 1,6 tile, presa em 0..1). `uv.y` (z / altura do mapa) não
// é usado aqui.
//
// COMO ENTRA NO BEVY
// `WaterMaterial = ExtendedMaterial<StandardMaterial, WaterExtension>` (materials.rs).
// `WaterExtension::fragment_shader()` aponta para este arquivo (handle `WATER_SHADER_HANDLE`,
// texto embutido com `include_str!`). Há um único material de água, compartilhado por todos os
// mapas (`SharedMaterials::water`, criado em `create_shared_materials`). O material base tem
// `alpha_mode: AlphaMode::Blend` (a água é translúcida e é desenhada na fila de transparentes),
// rugosidade 0,12 e reflectância 0,65; este shader sobrescreve cor, alfa, rugosidade,
// reflectância e normal. Do material base sobram as flags (modo de alfa, neblina...) e o restante
// do `PbrInput`.
//
// BINDINGS (grupo, binding, tipo, quem preenche)
//   @group(0) @binding(11)  `globals` (view do Bevy): `globals.time`, segundos desde o início;
//   @group(3) @binding(100) `water_params: WaterParams`, do campo `#[uniform(100)] params` de
//                           `WaterExtension`. As três cores são gravadas uma vez em
//                           `create_shared_materials`; `sparkle_intensity` é reescrito por
//                           lighting.rs a partir dos keyframes do dia (0,18 a 0,85; x0,4 na chuva).
// Em HLSL o uniform seria `cbuffer : register(b100, space3)`; em Vulkan, set 3, binding 100.
//
// O QUE É HERDADO DO PBR PADRÃO
// `pbr_input_from_standard_material` monta o `PbrInput` (posição, normal, direção da vista, flags e
// campos do StandardMaterial); `apply_pbr_lighting` faz a iluminação física (sol com sombras,
// demais luzes, luz ambiente); `main_pass_post_lighting_processing` aplica neblina e, quando o
// Bevy está configurado assim, tonemapping dentro do shader. É a mesma sequência do fragment
// padrão (`bevy_pbr::render::pbr`), sem `alpha_discard` (a água é Blend, não Mask) e sem o desvio
// para materiais "unlit".
//
// ESPAÇO DE COR
// As cores deste arquivo e de `WaterParams` são RGB LINEAR: chegam do Rust como `Vec4` crus, sem
// conversão sRGB. A iluminação é feita em linear; a conversão para a tela fica com o Bevy.
//
// DESKTOP x WEBGPU
// O mesmo texto roda nas duas plataformas (embutido no binário/wasm). O ruído usa só aritmética
// de `f32` (`fract`, `dot`, multiplicações), sem `sin` no hash, e o shader não lê nenhuma textura,
// então não há amostragem nem derivadas de tela envolvidas. `globals.time` volta a 0 a cada 3600 s
// (o Bevy envia `Time::elapsed_secs_wrapped()`): o padrão da água salta uma vez por hora, e em
// troca o `f32` do tempo nunca perde precisão.
//
// EQUIVALÊNCIAS
// Unreal: `Panner` + `Noise` (ondinhas rolando), `Lerp` (= `mix`), `SmoothStep`, entrada Normal do
// material (normal perturbada), Opacity (alfa). HLSL: `vec3<f32>` ~ `float3`, `mix` ~ `lerp`,
// `fract` ~ `frac`; `smoothstep`, `clamp`, `floor`, `dot` e `normalize` têm o mesmo nome.

import bevy_pbr::render::{
    forward_io::{VertexOutput, FragmentOutput},
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::{apply_pbr_lighting, main_pass_post_lighting_processing},
    mesh_view_bindings::globals,
};

// Parâmetros do material de água (o uniform do binding 100), espelho de `WaterParams` em
// materials.rs (`#[derive(ShaderType)]`, mesmos campos, tipos e ordem).
// Layout WGSL: três `vec4` nos bytes 0, 16 e 32, `sparkle_intensity` no byte 48 e `_pad` no byte
// 64 (um `vec3<f32>` alinha em 16 bytes), total de 80 bytes. O derive do Rust calcula o mesmo
// layout, então os dois lados concordam.
struct WaterParams {
    // Cor da água rasa, junto à margem (RGB linear; `a` não é usado).
    shallow_color: vec4<f32>,
    // Cor da água funda, no meio do lago/rio (RGB linear; `a` não é usado).
    deep_color: vec4<f32>,
    // Cor da espuma da margem (RGB linear; `a` não é usado).
    foam_color: vec4<f32>,
    // Intensidade dos brilhos de sol, de 0 (nenhum) a ~1. Muda com a hora do dia e a chuva.
    sparkle_intensity: f32,
    // Preenchimento: não é lido pelo shader, só ocupa espaço no struct.
    _pad: vec3<f32>,
}

// O uniform do material: grupo 3 (material), binding 100 (primeiro número livre da extensão).
@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> water_params: WaterParams;

// Hash pseudoaleatório de 2 entradas para 1 saída, resultado em [0, 1).
//
// É o "hash without sine" de Dave Hoskins: em vez do clássico `fract(sin(dot(p, k)) * 43758.5)`,
// usa só multiplicação, soma e `fract`, sem depender da precisão de `sin` na GPU. Determinístico:
// o mesmo `p` dá sempre o mesmo valor, e é isso que deixa o ruído "preso" ao mundo.
//   1. `fract(p.xyx * 0.1031)`: espalha as coordenadas em [0,1)^3 (`p.xyx` repete x para ter 3
//      canais);
//   2. `p3 += dot(p3, p3.yzx + 33.33)`: mistura os canais (cada um passa a depender de todos);
//   3. `fract((x + y) * z)`: dobra o resultado de volta para [0, 1).
// `terrain.wesl` tem uma cópia idêntica. No Unreal não há nó pronto; seria um nó Custom.
fn hash21(p: vec2<f32>) -> f32 {
    var p3 = fract(vec3<f32>(p.xyx) * 0.1031);
    p3 += dot(p3, p3.yzx + 33.33);
    return fract((p3.x + p3.y) * p3.z);
}

// Value noise 2D: valores aleatórios (`hash21`) nos cantos inteiros de uma grade, interpolados
// suavemente. Resultado em [0, 1], contínuo, com "manchas" de ~1 unidade de `p` (quem chama
// escolhe o tamanho multiplicando a coordenada).
//   `i` = canto inferior-esquerdo da célula (inteiro); `f` = posição dentro dela (0..1);
//   `u = f*f*(3 - 2f)`: curva de Hermite (a mesma de `smoothstep`), com derivada 0 nas bordas
//      da célula, o que esconde a grade (interpolação linear deixaria vincos visíveis);
//   dois `mix` em X (linha de baixo e de cima) e um em Y = interpolação bilinear suavizada.
// Custo: 4 hashes por chamada. Unreal: nó Noise com a função "Value".
fn wave_noise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    return mix(
        mix(hash21(i), hash21(i + vec2<f32>(1.0, 0.0)), u.x),
        mix(hash21(i + vec2<f32>(0.0, 1.0)), hash21(i + vec2<f32>(1.0, 1.0)), u.x),
        u.y
    );
}

// Fragment shader da água: calcula a cor, o alfa, a rugosidade, a reflectância e a normal de cada
// pixel da superfície e entrega tudo à iluminação PBR do Bevy.
//
// Algoritmo:
//   1. parte do `PbrInput` padrão do material;
//   2. duas camadas de ruído rolando = ondinhas;
//   3. cor rasa -> funda pela profundidade da malha (`uv.x`);
//   4. faixa de espuma animada na margem;
//   5. brilhos de sol cintilantes (soma à cor);
//   6. normal perturbada pelas ondinhas; alfa, rugosidade e reflectância fixos;
//   7. iluminação PBR + pós-processamento do passe principal.
// Custo por pixel: 3 chamadas de `wave_noise` (12 hashes) e 1 `sin`.
//
// `is_front`: `@builtin(front_facing)` (~ `SV_IsFrontFace` em HLSL); o Bevy usa para inverter a
// normal de faces de trás em materiais de dupla face.
@fragment
fn fragment(
    in: VertexOutput,
    @builtin(front_facing) is_front: bool,
) -> FragmentOutput {
    var pbr_input = pbr_input_from_standard_material(in, is_front);
    // Posição no plano do chão, em tiles. Atenção ao swizzle `.xz`: `wp.x` é o X do mundo (leste)
    // e `wp.y` é o Z do mundo (sul).
    let wp = in.world_position.xz;
    // Segundos (volta a 0 a cada hora).
    let t = globals.time;

    // Ondinhas da água de nascente: duas camadas de ruído rolando em direções diferentes.
    //   w1: escala 2,6 -> manchas de ~0,38 tile; o padrão desliza ~(-0,16; +0,11) tile/s;
    //   w2: escala 4,4 -> manchas de ~0,23 tile; o padrão desliza ~(+0,07; -0,11) tile/s.
    // (Somar `v*t` à coordenada faz o desenho andar no sentido -v, dividido pela escala.)
    // Como as direções diferem, a soma nunca parece uma textura única escorregando.
    let w1 = wave_noise(wp * 2.6 + vec2<f32>(t * 0.42, -t * 0.28));
    let w2 = wave_noise(wp * 4.4 + vec2<f32>(-t * 0.31, t * 0.48));
    // Média das duas camadas (0..1), usada nos brilhos.
    let combined = (w1 + w2) * 0.5;

    // A malha grava em `uv.x` a distância radial até a margem: 0 = margem, 1 = centro fundo
    // (a partir de 1,6 tile da margem). É uma profundidade "de mentira": a água é um plano e a cor
    // imita o fundo sumindo longe da margem (no Unreal lembra o `DepthFade`, que usa a
    // profundidade real da cena).
    let depth_factor = clamp(in.uv.x, 0.0, 1.0);
    // Cor base rasa -> funda. `smoothstep(0.08, 0.78, d)`: até d = 0,08 (~0,13 tile da margem) é
    // toda rasa, a partir de 0,78 (~1,25 tile) toda funda, com uma transição em S no meio.
    var water_col = mix(water_params.shallow_color.rgb, water_params.deep_color.rgb, smoothstep(0.08, 0.78, depth_factor));

    // Faixa de espuma animada, suave, na margem.
    // `shore_wave` (+-0,035) oscila no tempo (2,4 rad/s, período ~2,6 s) e no espaço (3,1 e 2,7 rad
    // por tile): a borda externa da espuma avança e recua como uma marola correndo pela margem.
    let shore_wave = sin(t * 2.4 + wp.x * 3.1 + wp.y * 2.7) * 0.035;
    // 1 bem na margem (d < 0,03), caindo a 0 em d ~ 0,105..0,175 (~0,17..0,28 tile): faixa fina
    // de borda macia.
    let foam_mask = 1.0 - smoothstep(0.03, 0.14 + shore_wave, depth_factor);
    // A espuma cobre no máximo 82%: um pouco da cor da água aparece por baixo.
    water_col = mix(water_col, water_params.foam_color.rgb, foam_mask * 0.82);

    // Brilhos de sol discretos, em forma de "diamante".
    // `floor(wp * 10.0)`: grade de células de 0,1 tile; a entrada é a mesma para todo pixel da
    // célula, então cada célula tem um valor constante (quadradinhos, no espírito do pixel-art).
    // `floor(t * 3.5) * 1.7`: desloca a amostra em degraus 3,5 vezes por segundo, então o valor de
    // cada célula muda de repente (cintila) em vez de deslizar.
    let cell_spark = wave_noise(floor(wp * 10.0) + vec2<f32>(floor(t * 3.5) * 1.7, 0.0));
    // A soma 0,65*combined + 0,42*cell_spark (máx. 1,07) só passa de 0,86 quando as ondinhas
    // estão altas E a célula sorteou um valor alto, o que deixa poucos pontos acesos; o
    // `smoothstep(0.86, 0.98, ..)` corta o resto. Multiplicado pela intensidade do momento do dia.
    let sparkle = smoothstep(0.86, 0.98, combined * 0.65 + cell_spark * 0.42) * water_params.sparkle_intensity;
    // Soma um branco-azulado à cor. Pode passar de 1,0, e como entra no albedo (não na emissão)
    // o brilho final ainda depende da luz que chega.
    water_col += vec3<f32>(sparkle * 0.75, sparkle * 0.85, sparkle * 0.95);

    // Normal perturbada para reflexos naturais do céu e do sol (bump procedural, sem textura).
    // (w - 0,5) * 0,26 vai de -0,13 a +0,13: a normal "para cima" inclina até ~7 graus em cada
    // eixo, seguindo as duas camadas de ondinhas, e o reflexo especular tremula junto. A normal é
    // substituída inteira, em espaço de MUNDO: assume água horizontal (é o que `build_water_mesh`
    // gera) e ignora a normal da malha. No Unreal seria ligar um vetor na entrada Normal (lá, por
    // padrão, em espaço tangente).
    let nx = (w1 - 0.5) * 0.26;
    let nz = (w2 - 0.5) * 0.26;
    pbr_input.N = normalize(vec3<f32>(nx, 1.0, nz));
    // Alfa (opacidade, porque o material é `Blend`): 82% na margem, 94% no meio; dá para ver mais
    // do leito perto da margem.
    pbr_input.material.base_color = vec4<f32>(water_col, mix(0.82, 0.94, depth_factor));
    // Superfície muito lisa: reflexo do sol pequeno e intenso (substitui o 0,12 do material base).
    pbr_input.material.perceptual_roughness = 0.14;
    // Reflectância especular na escala do Bevy: F0 = 0,16 * r^2, então 0,62 -> ~6% de reflexo
    // em incidência perpendicular (0,5 seria os 4% típicos de dielétricos). É um `vec3`, um valor
    // por canal.
    pbr_input.material.reflectance = vec3<f32>(0.62);

    var out: FragmentOutput;
    // Iluminação física (difusa + especular de todas as luzes, sombras, luz ambiente).
    out.color = apply_pbr_lighting(pbr_input);
    // Neblina, tonemapping no shader e pré-multiplicação de alfa (cada um quando ativo), como no
    // fragment padrão.
    out.color = main_pass_post_lighting_processing(pbr_input, out.color);
    return out;
}
