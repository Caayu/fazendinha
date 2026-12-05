// =================================================================================================
// wind_foliage.wesl: vento na folhagem (copas, capim do prado, culturas e mato do campo)
// =================================================================================================
//
// O QUE SE VÊ NA TELA
// Copas de árvore, tufos de grama do prado, culturas plantadas e mato/capim/flor-do-campo balançam
// com uma brisa que "viaja" pelo vale. A base de cada planta fica presa ao chão e só a parte de
// cima se desloca; plantas vizinhas balançam quase juntas e plantas distantes estão em outro ponto
// da rajada, então dá para ver a onda atravessar o mapa.
//
// ESTÁGIO DO PIPELINE
// Só VERTEX shader (`@vertex fn vertex`): move cada vértice em espaço de mundo antes da
// rasterização. Cor, textura, alpha mask e iluminação continuam no fragment shader PBR padrão do
// Bevy, porque `WindExtension` não troca o fragment.
//
// COMO ENTRA NO BEVY
// `materials.rs` define `WindMaterial = ExtendedMaterial<StandardMaterial, WindExtension>`.
// `ExtendedMaterial` junta um material base (aqui o PBR padrão, com textura, rugosidade, modo de
// alfa, cull mode...) a uma "extensão" com dados e shaders próprios. `WindExtension` implementa
// `MaterialExtension::vertex_shader()` apontando para este arquivo. O texto é embutido no
// executável com `include_str!` e registrado com `Shader::from_wesl` no `CozyMaterialsPlugin`
// (handle fixo `WIND_SHADER_HANDLE`). Analogias: no Unreal é a entrada World Position Offset de um
// material (a função `SimpleGrassWind` faz algo parecido); no Unity, uma função de vértice que
// desloca a posição antes do resto do shader.
//
// QUEM USA (instâncias de `WindParams`, gravadas uma vez quando o material é criado)
//   * `tree_canopy_wind`    (materials.rs): strength 0,085, speed 1,55, anchor_y 1,15,
//                           height_scale 2,35 (copas: o tronco abaixo de 1,15 fica parado);
//   * `meadow_foliage_wind` (materials.rs): strength 0,065, speed 2,15, anchor_y 0,0,
//                           height_scale 0,42 (tufos baixos do prado);
//   * `wind_sprite`         (actors.rs): culturas e mato/capim/flor; strength 0,015 a 0,05
//                           (menos no broto e no inverno), speed 2,1, anchor_y 0,05,
//                           height_scale 0,95.
//
// BINDINGS (grupo, binding, tipo, quem preenche)
//   @group(0) @binding(11) `globals` (view do Bevy, importado de `mesh_view_bindings`): o tempo;
//   @group(2)              dados por malha/instância (matriz `world_from_local`), lidos pelas
//                          funções de `mesh_functions` a partir de `instance_index`;
//   @group(3) @binding(100) `wind: WindParams`: o uniform deste material, gravado pelo Rust a
//                          partir do campo `#[uniform(100)] wind` de `WindExtension` (derive
//                          `AsBindGroup`).
// O grupo 3 é o do material (`constants::MATERIAL_BIND_GROUP`, constante que o Bevy injeta no
// WESL). Os números 0 a 99 ficam com o `StandardMaterial` base no mesmo grupo e a extensão começa
// em 100, como no exemplo `extended_material` do Bevy. Equivalências: em HLSL/D3D12 seria
// `register(b100, space3)`; em Vulkan, descriptor set 3, binding 100; `var<uniform>` corresponde
// a um `cbuffer`/`ConstantBuffer`.
//
// O QUE É HERDADO DO PADRÃO
// O corpo é uma cópia do vertex shader padrão do Bevy (`bevy_pbr::render::mesh`, função
// `vertex`) sem skinning e sem morph targets, mais as linhas do vento. Tudo o que vem depois de
// `out.position` só repassa atributos (normal, UV, tangente, cor) para o fragment PBR.
//
// LIMITAÇÕES QUE VALE CONHECER
// * A normal não acompanha o deslocamento (é a da malha parada); como o topo anda no máximo
//   cerca de 0,2 tile, a diferença de luz é pequena.
// * Sombra projetada: `WindExtension` não troca `prepass_vertex_shader`, e o Bevy desenha os mapas
//   de sombra com o pipeline de prepass, então a sombra que a planta projeta é a da malha parada.
// * `globals.time` é `Time::elapsed_secs_wrapped()` do Bevy: volta a 0 a cada 3600 s (1 h). Nesse
//   instante a fase de todas as plantas salta uma vez. Em troca, o `f32` nunca passa de 3600 e
//   mantém resolução de ~0,25 ms.
//
// DESKTOP x WEBGPU
// O mesmo arquivo roda nas duas plataformas (Vulkan/DX12 via wgpu no desktop, WebGPU no navegador):
// o texto vai embutido no binário/wasm, então a web não baixa o shader à parte, e nada aqui
// depende de `GraphicsProfile`. O `instance_index` é sempre o de `vertex_no_morph` (o vértice
// como chegou), igual ao shader padrão do Bevy, que documenta isso como contorno de um bug do
// wgpu no DX12. No navegador, o console mostra um aviso conhecido de import deste arquivo
// resolvido tarde, sem efeito visível (docs/hd2d-full-world/TEST_REPORT.md). Tudo é `f32`.
//
// GLOSSÁRIO WGSL/WESL -> HLSL
// `vec4<f32>` ~ `float4`; `mat4x4<f32>` ~ `float4x4`; `let` = valor imutável, `var` = variável;
// `@vertex` = entry point do vertex shader; `@if(X)` é compilação condicional do WESL
// (~ `#ifdef X`), com X definido pelo Bevy conforme os atributos que a malha tem; `import` traz
// funções de outros módulos WESL (~ `#include`, mas com nomes qualificados).

import bevy_pbr::render::{
    mesh_functions,
    forward_io::{Vertex, VertexOutput, decompress_vertex},
    view_transformations::position_world_to_clip,
    mesh_view_bindings::globals,
};

// Parâmetros do vento de UM material (o uniform do binding 100).
// Layout: 4 x f32 = 16 bytes, na mesma ordem de `WindParams` em materials.rs; o
// `#[derive(ShaderType)]` do lado Rust escreve os bytes seguindo as regras de alinhamento do WGSL,
// por isso os dois structs precisam ter os mesmos campos, tipos e ordem.
struct WindParams {
    // Amplitude do deslocamento, em unidades de mundo (tiles) por unidade de `bend`. Como `bend`
    // chega a 2,25, o topo anda até 2,25 x strength em X (copa: ~0,19 tile; prado: ~0,15 tile).
    strength: f32,
    // Velocidade angular da rajada, em radianos por segundo (multiplica o tempo dentro do `sin`).
    // Período da onda principal = 2*pi/speed: ~4,1 s nas copas (1,55) e ~2,9 s no prado (2,15).
    speed: f32,
    // Altura da "âncora", no espaço LOCAL da malha (em unidades de mundo quando o objeto não tem
    // escala): o que está nesta altura ou abaixo dela fica parado (tronco, raiz, pé do sprite).
    anchor_y: f32,
    // Distância acima da âncora, em unidades locais, em que a curvatura vale 1. Menor = a planta
    // dobra mais perto do chão.
    height_scale: f32,
}

// O uniform do material: grupo 3 (material), binding 100 (primeiro número livre da extensão).
@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> wind: WindParams;

// Vertex shader: chamado uma vez por vértice de cada malha que usa um `WindMaterial`.
// Entrada `vertex_no_morph`: o vértice como está no buffer (possivelmente comprimido), com
// `instance_index` para achar a matriz da malha. Saída `VertexOutput`: posição de recorte (clip)
// para a rasterização e os atributos interpolados que o fragment PBR lê.
//
// Algoritmo:
//   1. descomprime o vértice e leva a posição do espaço local para o de mundo;
//   2. mede a altura local acima da âncora -> fator de curvatura `bend` (0 na base);
//   3. calcula a rajada a partir do tempo e da posição no MUNDO (fase espacial);
//   4. soma o deslocamento em X e Z à posição de mundo e projeta para o clip;
//   5. repassa normal, UV, tangente, cor e índices como o shader padrão do Bevy.
// Custo: constante por vértice (3 `sin`/`cos` a mais que o shader padrão).
@vertex
fn vertex(vertex_no_morph: Vertex) -> VertexOutput {
    var out: VertexOutput;
    // Atributos descomprimidos (o Bevy pode guardar posição/normal/UV comprimidos no buffer).
    let vertex = decompress_vertex(vertex_no_morph, vertex_no_morph.instance_index);
    // Matriz modelo (local -> mundo) desta instância; em Unity/Unreal, a "object to world".
    let world_from_local = mesh_functions::get_world_from_local(vertex_no_morph.instance_index);

    // Posição do vértice no mundo (`vec4` com w = 1), em tiles: X = leste, Y = altura, Z = sul.
    var world_pos = mesh_functions::mesh_position_local_to_world(
        world_from_local,
        vec4<f32>(vertex.position, 1.0)
    );

    // Brisa que viaja pelo vale, com peso suave acima de `anchor_y` para que raízes e troncos
    // fiquem presos ao chão.
    //
    // `h_factor`: altura normalizada do vértice acima da âncora, no espaço LOCAL da malha
    // (`vertex.position.y`, antes da matriz de mundo):
    //   (y - anchor_y) / height_scale  -> 0 na âncora, 1 a `height_scale` acima dela;
    //   `max(height_scale, 0.05)`       -> evita divisão por zero com um parâmetro pequeno demais;
    //   `clamp(.., 0.0, 1.5)`           -> abaixo da âncora fica 0 (parado) e o topo para em 1,5.
    // Nas malhas de cenário (montadas já em coordenadas de mundo, com `Transform::IDENTITY`) o Y
    // local é a altura acima do chão; nos sprites de cultura/mato (um quad por entidade) é a
    // altura acima do pé do sprite.
    let h_factor = clamp((vertex.position.y - wind.anchor_y) / max(wind.height_scale, 0.05), 0.0, 1.5);
    // Curvatura quadrática (0 a 2,25): perto da âncora quase nada se mexe e o deslocamento cresce
    // depressa para cima, o perfil de uma haste flexível presa embaixo. Com um fator linear a base
    // pareceria escorregar.
    let bend = h_factor * h_factor;
    // Fase temporal em radianos.
    let t = globals.time * wind.speed;
    // Fase espacial em radianos: 0,65 rad por tile em X e 0,45 rad por tile em Z. Plantas em
    // lugares diferentes ficam em pontos diferentes da onda, então não balançam em uníssono. Como
    // o argumento é `t + phase`, a crista anda para -X/-Z (oeste/norte) a speed/0,79 tiles por
    // segundo (0,79 = |(0,65; 0,45)|), com comprimento de onda 2*pi/0,79 ~ 8 tiles.
    let phase = world_pos.x * 0.65 + world_pos.z * 0.45;
    // Rajada em X: duas senoides somadas, a principal (peso 0,7) e uma mais rápida (2,1x no
    // tempo, 1,7x no espaço, peso 0,3) que quebra a regularidade. Como 2,1 não é inteiro, o padrão
    // não se repete a cada ciclo da principal, o que lembra rajadas. |gust| <= 1.
    let gust = sin(t + phase) * 0.7 + sin(t * 2.1 + phase * 1.7) * 0.3;

    // Deslocamento horizontal (X, a horizontal da tela): rajada x força x curvatura.
    world_pos.x += gust * wind.strength * bend;
    // Deslocamento em profundidade (Z): uma terceira oscilação (cosseno a 0,85x a frequência) com
    // 42% da amplitude. O topo descreve uma órbita achatada (curva de Lissajous) em vez de ir e
    // voltar numa linha reta.
    world_pos.z += cos(t * 0.85 + phase) * wind.strength * 0.42 * bend;

    // Posição de mundo deslocada: o fragment PBR a usa para luz, sombras recebidas e neblina.
    out.world_position = world_pos;
    // Posição de recorte (`@builtin(position)`, ~ `SV_Position` em HLSL): mundo -> câmera ->
    // projeção, com a matriz `clip_from_world` da view.
    out.position = position_world_to_clip(world_pos.xyz);

    // Daqui para baixo é o repasse do shader padrão do Bevy; cada bloco só existe quando a malha
    // tem o atributo correspondente (o `@if` remove a linha quando o define não está ligado).
    //
    // Normal local -> mundo (com a inversa-transposta da matriz modelo, que o Bevy guarda por
    // instância). É a normal da malha parada (ver o cabeçalho).
    @if(VERTEX_NORMALS)
    out.world_normal = mesh_functions::mesh_normal_local_to_world(
        vertex.normal,
        vertex_no_morph.instance_index
    );

    // Coordenadas de textura (UV0 e UV1), repassadas sem mudança: a textura do sprite ou da copa
    // acompanha o vértice deslocado.
    @if(VERTEX_UVS_A)
    out.uv = vertex.uv;

    @if(VERTEX_UVS_B)
    out.uv_b = vertex.uv_b;

    // Tangente (para normal maps), levada ao mundo com a mesma matriz.
    @if(VERTEX_TANGENTS)
    out.world_tangent = mesh_functions::mesh_tangent_local_to_world(
        world_from_local,
        vertex.tangent,
        vertex_no_morph.instance_index
    );

    // Cor por vértice: as malhas de cenário pintam copas e grama com ela.
    @if(VERTEX_COLORS)
    out.color = vertex.color;

    @if(VERTEX_OUTPUT_INSTANCE_INDEX)
    out.instance_index = vertex_no_morph.instance_index;

    // Nível de "dither" do crossfade de LOD por distância (visibility ranges do Bevy).
    // `world_from_local[3]` é a 4ª COLUNA da matriz, a translação (origem do objeto no mundo): em
    // WGSL as matrizes são indexadas por coluna, enquanto em HLSL `m[3]` seria a 4ª linha.
    @if(VISIBILITY_RANGE_DITHER)
    out.visibility_range_dither = mesh_functions::get_visibility_range_dither_level(
        vertex_no_morph.instance_index,
        world_from_local[3]
    );

    return out;
}
