# Arquitetura Técnica — Experimento Cozy HD-2D

## 1. Visão Geral e Princípios de Isolamento

O experimento **Fazendinha Vale Verde — Cozy HD-2D** foi projetado para validar a transição visual do jogo para um ambiente tridimensional genuíno em **Rust + Bevy 0.20.1 + WESL/WGSL**, mantendo **100% de compatibilidade** com a versão 2D existente na branch `main` e evitando qualquer duplicação das regras de simulação.

### Decisões Estruturais Principais

1. **Núcleo compartilhado como biblioteca Rust (`rlib` + `cdylib`)**
   - O `Cargo.toml` raiz passou a expor `crate-type = ["cdylib", "rlib"]`.
   - O binário WebAssembly 2D original (`fazendinha_wasm.wasm` consumido por `web/app.js`) permanece intacto, passando integralmente nas suítes Rust e Node.js.
   - O novo módulo [`src/hd2d_sprites.rs`](../../../../src/hd2d_sprites.rs) reutiliza diretamente as rotinas procedurais existentes em [`src/render.rs`](../../../../src/render.rs) (`draw_humanoid`, `draw_tool_swing`, `draw_crop_sprite`, `draw_animal`, `draw_farm_plot`, `render_item_icon_buf`) sobre buffers RGBA transparentes (`0x00000000`), removendo apenas a sombra elíptica 2D pré-assada (`alpha < 120`) para que os sprites recebam sombras 3D reais e sombra de contato no solo.

2. **Propriedade segura do estado sem `UnsafeCell` global**
   - Enquanto o host WASM 2D legado mantém sua interface C/JS single-threaded, o crate experimental [`crates/cozy_hd2d`](../../../../crates/cozy_hd2d/Cargo.toml) instancia `fazendinha_wasm::world::Game` diretamente dentro do recurso controlado do ECS da Bevy (`SimResource { pub game: Game, pub time_paused: bool }` em [`simulation.rs`](../../../../crates/cozy_hd2d/src/simulation.rs)).
   - Nenhum `static` ou `UnsafeCell` é compartilhado entre sistemas concorrentes da Bevy.

3. **Crate Experimental Isolado (`crates/cozy_hd2d`)**
   - Possui `[workspace]` próprio para não poluir o `Cargo.lock` leve da raiz 2D com as dependências gráficas da Bevy.
   - Compila a partir do mesmo código-fonte tanto para **Windows nativo (Vulkan/DX12)** quanto para **WebAssembly + WebGPU (`wasm32-unknown-unknown`)**.

---

## 2. Organização Modular (`crates/cozy_hd2d/src/`)

| Módulo | Responsabilidade |
| :--- | :--- |
| [`main.rs`](../../../../crates/cozy_hd2d/src/main.rs) | Inicialização da `App` Bevy `0.20`, parsing de argumentos CLI/URL (`--profile`, `--width`, `--height`, `--capture-showcase`, `--benchmark`) e encadeamento determinístico dos sistemas de `Update`. |
| [`materials.rs`](../../../../crates/cozy_hd2d/src/materials.rs) | Definição de `GraphicsProfile` (`Desktop` vs `Web`), embutimento estático dos shaders WESL (`Shader::from_wesl`), extensões PBR (`TerrainMaterial`, `WaterMaterial`, `WindMaterial`) e geração do `splat_image` (`44×32` `Rgba8Unorm`). |
| [`meshes.rs`](../../../../crates/cozy_hd2d/src/meshes.rs) | Construtor procedural `MeshBuilder` com normais, UVs e cores por vértice em espaço linear; geração em lotes (*batched meshes*) do terreno esculpido, casa detalhada, celeiro, galinheiro, cercas conectadas, poço de pedra, caixa de remessa, postes, píer, árvores volumétricas e vegetação rasteira. |
| [`lighting.rs`](../../../../crates/cozy_hd2d/src/lighting.rs) | Ciclo solar natural contínuo baseado em `game.minutes` (amanhecer rosado, meio-dia luminoso, entardecer pêssego e noite azulada legível), configuração das cascatas de sombra (`CascadeShadowConfig`) e ativação suave das janelas emissivas e `PointLight` noturnos. |
| [`simulation.rs`](../../../../crates/cozy_hd2d/src/simulation.rs) | Ponte com `Game`: câmera ortográfica inclinada (`40°`), projeção por *raycast* do cursor no plano `Y = 0`, movimentação `WASD`, uso de ferramentas/sementes/colheita, sincronização incremental de canteiros e sprites `ImageSampler::nearest()`, partículas de chaminé/vaga-lumes e áudio pastoral procedural (`Pitch`). |
| [`ui.rs`](../../../../crates/cozy_hd2d/src/ui.rs) | HUD aconchegante (calendário, relógio, ouro, energia, cargas do regador, *hotbar* de 10 espaços com ícones pixel art nítidos, *toasts* e painel `F3` com FPS e percentis P50/P95/P99). |
| [`showcase.rs`](../../../../crates/cozy_hd2d/src/showcase.rs) | Automação de capturas reais via GPU (`Screenshot::primary_window()`) após aquecimento completo dos pipelines assíncronos e medição objetiva de *frame times* em JSON. |

---

## 3. Mapeamento Espacial 2D → 3D e Oclusão

A simulação original opera em coordenadas 2D onde cada tile possui `TILE = 16` pixels na grade `44 × 32` (`MapId::Farm`):

- **Conversão direta sem deriva:** `x_3d = px / 16.0`, `z_3d = py / 16.0`, plano caminhável em `y_3d = 0.0`. O tile `(tx, ty)` ocupa exatamente `[tx, tx + 1] × [ty, ty + 1]` no plano `XZ`.
- **Seleção de tiles por projeção 3D:** `Camera::viewport_to_world` projeta um raio 3D a partir da posição do cursor até `InfinitePlane3d::new(Vec3::Y)` em `Y = 0.0`, garantindo correspondência exata entre tile visual, retículo 3D, colisão e `game.use_active_item(tx, ty)`.
- **Sprites 2D integrados ao Z-buffer 3D:** cada sprite utiliza pivô na base (`y = 0.0`), leve inclinação de `-6°` com compensação vertical ortográfica (`1.0 / cos(34°)`), filtragem `ImageSampler::nearest()` e `AlphaMode::Mask(0.5)`. Isso assegura:
  1. Proporção 1:1 dos pixels na câmera ortográfica inclinada a `40°`;
  2. Ausência total de intersecção/corte contra paredes verticais e cercas próximas;
  3. Escrita real no *depth buffer* e projeção coerente de sombras solares no terreno;
  4. Oclusão automática atrás de copas de árvores, telhados e construções.

---

## 4. Shaders Personalizados (WESL / WGSL)

Foram escritos apenas três shaders enxutos sobre o pipeline PBR oficial da Bevy `0.20` (`ExtendedMaterial<StandardMaterial, ...>`), evitando criar uma engine paralela:

1. **[`terrain.wesl`](../../../../crates/cozy_hd2d/assets/shaders/terrain.wesl):** combina *domain warping* procedural para transições orgânicas entre grama campestre, estradas de terra batida com seixos e margens do lago, enquanto preserva alinhamento exato por tile nos canteiros arados (`splat_tile.g`), perturbando a normal `pbr_input.N` em sulcos 3D e diferenciando claramente a rugosidade e o albedo entre **terra arada seca** (`roughness = 0.88`) e **terra regada úmida** (`roughness = 0.22`), além de nuvens suaves projetadas (*cloud dapple*).
2. **[`water.wesl`](../../../../crates/cozy_hd2d/assets/shaders/water.wesl):** ondas duplas em rolagem contínua perturbando a normal para reflexos solares e celestes, gradiente turquesa-cerúleo por profundidade radial (`uv.x`), faixa animada de espuma na margem e brilhos solares discretos.
3. **[`wind_foliage.wesl`](../../../../crates/cozy_hd2d/assets/shaders/wind_foliage.wesl):** deslocamento suave de vértices ponderado quadraticamente acima de `anchor_y`, mantendo troncos e raízes firmemente ancorados ao solo enquanto copas de árvores, grama alta, flores silvestres e plantações reagem à brisa do vale.

---

## 5. Estratégia de Desempenho e Perfis Gráficos

- **Batching estático por material compartilhado:** toda a arquitetura 3D da fazenda (casa, celeiro, galinheiro, cercas, poço, postes, árvores e milhares de tufos de grama/flores) é consolidada na inicialização em **14 malhas agrupadas** compartilhando `SharedMaterials`, reduzindo drasticamente *draw calls* na CPU e GPU.
- **Zero alocação recorrente no loop principal:** texturas de culturas (`12 × 4`), obstáculos (`1..=7`) e animais (`3 × 2 × 2`) são pré-geradas uma única vez; o `splat_image` (`44×32`) e o sprite `40×40` do fazendeiro só enviam dados à GPU quando um canteiro ou quadro de animação efetivamente muda.
- **Perfis `Desktop` e `Web` (alternáveis em tempo real com `F4` ou `--profile`):**
  - `Desktop`: mapa de sombras direcional `2048×2048` com `3` cascatas concentradas na distância útil da câmera (`16..58` unidades) e densidade completa de vegetação campestre (`4` tufos/tile).
  - `Web`: mapa de sombras `1024×1024` com `2` cascatas e densidade otimizada (`2` tufos/tile), compartilhando exatamente os mesmos shaders, iluminação e simulação.
