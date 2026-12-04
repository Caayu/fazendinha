# Fazendinha Vale Verde — Experimento Cozy HD-2D

Demonstração experimental transformando a fazenda de **Fazendinha Vale Verde** em um mundo rural **Cozy HD-2D** genuinamente tridimensional com **Rust + Bevy 0.20.1 + shaders WESL/WGSL**, executável nativamente no **Windows** e no navegador via **WebAssembly + WebGPU**, consumindo diretamente a simulação existente (`Game`) sem duplicar regras de gameplay.

---

## 1. Comparativo Visual (2D Original vs. Cozy HD-2D)

| Versão 2D Original (`480×270` Software) | Experimento Cozy HD-2D (`Meio-Dia Solar`) |
| :---: | :---: |
| ![Fazenda 2D Original](./screenshots/original_2d_farm.png) | ![Fazenda Cozy HD-2D Meio-Dia](./screenshots/hd2d_noon.png) |

### Ciclo de Iluminação Solar Natural (Sem Sépia, Sem Sombras Escuras)

| Amanhecer Rosado (`06:15` — `F5`) | Entardecer Pêssego (`17:45` — `F7`) |
| :---: | :---: |
| ![Amanhecer](./screenshots/hd2d_dawn.png) | ![Entardecer](./screenshots/hd2d_sunset.png) |

| Noite Azulada e Janelas Aconchegantes (`21:00` — `F8`) | Gameplay Ativo + Métricas (`10:00`) |
| :---: | :---: |
| ![Noite](./screenshots/hd2d_night.png) | ![Gameplay](./screenshots/hd2d_gameplay_action.png) |

### Áreas da Fazenda e Execução WebGPU no Navegador

| Lago da Nascente (`water.wesl`) | Pasto Cercado, Celeiro e Galinheiro | Navegador WebAssembly + WebGPU (`103 FPS`) |
| :---: | :---: | :---: |
| ![Lago](./screenshots/hd2d_pond.png) | ![Pasto](./screenshots/hd2d_pasture.png) | ![WebGPU](./screenshots/hd2d_webgpu_browser.png) |

---

## 2. Como Compilar e Executar

Todos os comandos abaixo partem da raiz do repositório na branch `experiment/cozy-hd2d`:

### A. Versão Nativa Windows (Recomendada para máxima nitidez e 120+ FPS)

```powershell
# Compilar e executar em modo Release (perfil Desktop padrão)
cargo run --release --manifest-path crates/cozy_hd2d/Cargo.toml

# Opcional: escolher resolução e exibir overlay de performance (FPS + P50/P95/P99)
cargo run --release --manifest-path crates/cozy_hd2d/Cargo.toml -- --width 2560 --height 1440 --show-perf
```

### B. Versão Navegador (WebAssembly + WebGPU, hospedagem 100% estática)

Pré-requisito único (já instalado no ambiente): `wasm-bindgen-cli` compatível com `0.2.130` e target `wasm32-unknown-unknown`.

```powershell
# 1. Compilar WASM Release e gerar pacote estático em crates/cozy_hd2d/web/pkg
powershell -ExecutionPolicy Bypass -File crates/cozy_hd2d/build-web.ps1

# 2. Servir os arquivos estáticos localmente (qualquer servidor estático funciona)
node crates/cozy_hd2d/serve-web.mjs 8090
```

Abra `http://127.0.0.1:8090/` em um navegador moderno com **WebGPU** habilitado (Chrome, Edge ou Firefox recente). Caso o navegador não disponha de WebGPU, uma tela informativa clara em português será apresentada automaticamente.

### C. Versão Web 2D Clássica (Integralmente Preservada)

```powershell
npm run build
npm test
# Basta servir a pasta ./web original normalmente
```

---

## 3. Controles na Demonstração HD-2D

| Entrada | Ação |
| :--- | :--- |
| `W A S D` ou Setas | Andar suavemente pela fazenda |
| Cursor do Mouse | Selecionar tile por projeção 3D sobre o terreno |
| Clique Esquerdo ou `Espaço` | Usar ferramenta ou plantar semente selecionada |
| Clique Direito ou `E` | Colher lavoura madura, interagir ou descansar na porta da casa |
| `1`–`9`, `0` ou Roda do Mouse | Alternar slot ativo da *hotbar* (ou clicar no slot) |
| `N` | Dormir até o amanhecer (avança o dia e cresce lavouras regadas) |
| `Z` / `X` (ou `+` / `-`) | Ajustar zoom da câmera ortográfica |
| `F5` / `F6` / `F7` / `F8` | Saltar para Amanhecer / Meio-Dia / Entardecer / Noite |
| `P` | Pausar/retomar avanço automático do relógio solar |
| `M` | Silenciar/ativar atmosfera sonora e efeitos |
| `F3` | Exibir/ocultar telemetria ao vivo (FPS + P50/P95/P99 `ms`) |
| `F4` | Alternar perfil gráfico (`Desktop` ↔ `Web`) em tempo real |
| `F2` | Ocultar/exibir HUD para contemplar a paisagem |

---

## 4. Documentação Detalhada do Experimento

- [Arquitetura Técnica e Shaders WESL](./architecture.md)
- [Direção Artística e Iluminação Solar](./art-direction.md)
- [Desempenho Medido (1440p, 4K e WebGPU) e Matriz PASS/FAIL](./performance-and-validation.md)
- [Estimativa Honesta de Esforço para Migração Completa](./migration-estimate.md)
- [Estado Atual, Licenciamento e Próximos Passos (Handoff)](./handoff.md)
