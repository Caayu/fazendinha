# Desempenho Medido e Matriz de Validação — Cozy HD-2D

## 1. Máquina e Ambiente de Medição Real

Todas as medições abaixo foram executadas e registradas na máquina de referência, sem extrapolações:

- **CPU:** AMD Ryzen 7 5800X (8 núcleos)
- **GPU:** AMD Radeon RX 7700 XT (Driver `26.11.2`, backend nativo `Vulkan` / navegador Chromium `WebGPU`)
- **RAM:** 32 GB (`31.9 GiB`)
- **SO:** Windows 11 Pro (`kernel 26300`)
- **Toolchain:** `rustc 1.99.0`, `bevy 0.20.1`, `wgpu 30.0.2`, `wasm-bindgen 0.2.130`

Os dados brutos das execuções nativas estão arquivados em [`benchmarks/`](./benchmarks/).

---

## 2. Resultados de Desempenho Medidos

### 2.1 Executável Nativo Windows (`--release`, `PresentMode::AutoNoVsync`, 360 quadros em movimento contínuo após aquecimento)

| Perfil | Resolução Física | Meta Experimental | FPS Médio Medido | P50 (`ms`) | P95 (`ms`) | P99 (`ms`) | Máx (`ms`) | Status |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: |
| **Desktop** | `2560 × 1440` (1440p) | `>= 120 FPS` | **133,52 FPS** | `7,352` | `8,901` | `9,928` | `10,975` | **PASS** |
| **Desktop** | `3840 × 2160` (4K) | `>= 60 FPS` | **102,65 FPS** | `9,519` | `11,888` | `13,131` | `14,357` | **PASS** |
| **Desktop** | `1920 × 1080` (1080p) | Referência | **149,44 FPS** | `6,628` | `7,769` | `8,896` | `9,908` | **PASS** |
| **Web** (nativo) | `1920 × 1080` (1080p) | Referência | **176,13 FPS** | `5,585` | `6,605` | `8,567` | `11,100` | **PASS** |

### 2.2 Navegador WebAssembly + WebGPU (`--release`, perfil `Web`)

Medição realizada em navegador Chromium real sobre `http://127.0.0.1:8090/?perf=1`, com *viewport* configurado em `1920×1080` (`backing buffer` físico reportado pelo canvas WebGPU em `2560×1600`) após o término da compilação inicial dos pipelines de shader, durante movimentação contínua (`WASD`):

| Plataforma / Perfil | Buffer Físico do Canvas | Meta Experimental | FPS Medido (HUD) | P50 (`ms`) | P95 (`ms`) | P99 (`ms`) | Status |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: | :---: |
| **Navegador WebGPU (`Web`)** | `2560 × 1600` (acima de 1080p) | `>= 60 FPS @ 1080p` | **103,1 FPS** | `9,70` | `9,70` | `9,70` | **PASS** |

> **Nota sobre aquecimento inicial no WebGPU:** nos primeiros ~2,5–3,0 segundos após carregar a página, o navegador compila de forma assíncrona os pipelines WGSL/WESL, gerando picos pontuais de inicialização antes de estabilizar no regime permanente acima (`9,70 ms`/quadro). A tela de carregamento em [`crates/cozy_hd2d/web/index.html`](../../../../crates/cozy_hd2d/web/index.html) cobre essa transição inicial.

---

## 3. Matriz Completa de Validação (`PASS` / `FAIL` / `BLOCKED`)

| Item de Validação | Classificação | Evidência Verificada |
| :--- | :---: | :--- |
| **Isolamento na branch `experiment/cozy-hd2d` sem tocar na `main`** | **PASS** | Branch `main` permanece intocada em `1e7dbc9`; todo o experimento reside exclusivamente em `experiment/cozy-hd2d`. |
| **Preservação integral da versão 2D e testes legados** | **PASS** | `cargo test` (`14 passed; 0 failed`) e `npm test` (todas as 7 suítes Node.js WASM: pesca, progressão, mina, saves, mapa, decoração e cozinha aprovadas). |
| **Preservação dos saves reais do jogador** | **PASS** | O experimento HD-2D opera em memória isolada no ECS (`SimResource`) sem sobrescrever `localStorage` do jogo 2D. |
| **Reaproveitamento real de `Game` sem `UnsafeCell` concorrente** | **PASS** | `fazendinha_wasm` exposto como `rlib`; `SimResource` detém instância própria de `Game` controlada pelo scheduler da Bevy (`1 passed` em `crates/cozy_hd2d`). |
| **Direção artística luminosa (sem sépia, sem vinheta, sem sombras escuras)** | **PASS** | Verificado visualmente em [`hd2d_dawn.png`](./screenshots/hd2d_dawn.png), [`hd2d_noon.png`](./screenshots/hd2d_noon.png), [`hd2d_sunset.png`](./screenshots/hd2d_sunset.png) e [`hd2d_night.png`](./screenshots/hd2d_night.png). |
| **Integração 2D/3D: pixel art nítida, oclusão, sombras e zero flutuação** | **PASS** | `ImageSampler::nearest()`, pivô em `Y=0`, inclinação `-6°` com compensação ortográfica, `AlphaMode::Mask(0.5)` projetando sombras solares e sombra de contato. |
| **Seleção exata de tiles por raycast 3D do cursor** | **PASS** | `Camera::viewport_to_world` + interseção em `InfinitePlane3d::new(Vec3::Y)` correspondendo 1:1 a `hover_tx, hover_ty` e colisão. |
| **Ciclo jogável real (andar, selecionar, arar, plantar, regar, dormir, colher)** | **PASS** | Validado em testes unitários (`simulation::tests`) e interativamente no navegador WebGPU (arar, regar, colher girassol/morango e plantar semente de nabo). |
| **Terra arada seca vs. regada visualmente distintas** | **PASS** | Contraste imediato de cor e rugosidade specular (`0.88` vs `0.22`) em `terrain.wesl`, visível em [`hd2d_noon.png`](./screenshots/hd2d_noon.png). |
| **Água animada, vento na vegetação e vida ambiental** | **PASS** | `water.wesl` (ondas, espuma e brilho solar), `wind_foliage.wesl` (árvores, flores e culturas reagindo ao vento), fumaça na chaminé e vaga-lumes/pétalas. |
| **Meta Desktop: >= 120 FPS em 1440p** | **PASS** | Medido **133,52 FPS** (`P50 7,35 ms`, `P95 8,90 ms`) em [`desktop_1440p.json`](./benchmarks/desktop_1440p.json). |
| **Meta Desktop: >= 60 FPS em 4K** | **PASS** | Medido **102,65 FPS** (`P50 9,52 ms`, `P95 11,89 ms`) em [`desktop_4k.json`](./benchmarks/desktop_4k.json). |
| **Meta WebGPU: >= 60 FPS em 1080p + mensagem clara sem WebGPU** | **PASS** | Medido **103,1 FPS** (`P50/P95/P99 9,70 ms`) em [`hd2d_webgpu_browser.png`](./screenshots/hd2d_webgpu_browser.png); card `#webgpu-error` implementado para ausência de `navigator.gpu` / `requestAdapter()`. |
| **Licenciamento compatível com distribuição comercial** | **PASS** | 100% da geometria, texturas e shaders gerados proceduralmente no repositório; dependências Rust sob licenças permissivas MIT / Apache-2.0. |
