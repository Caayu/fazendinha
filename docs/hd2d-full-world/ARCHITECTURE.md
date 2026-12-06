# Arquitetura — Cozy HD-2D (mundo completo)

Crate: `crates/cozy_hd2d` (workspace próprio, Bevy 0.20.1, shaders WESL/WGSL).
Simulação: `fazendinha_wasm::world::Game` (crate raiz), **a mesma** usada pela versão 2D.
O jogo 2D a usa pela API C de `src/wasm_api.rs` e desenha com `src/render/`.

> Para aprender o código passo a passo, comece por [`docs/learning/00-START-HERE.md`](../learning/00-START-HERE.md).
> As decisões estruturais, com alternativas e critérios de revisão, estão em [`docs/adr/`](../adr/README.md).

```
                ┌───────────────────────────── crate raiz (fazendinha_wasm) ─────────────────────────────┐
                │ Game (world/mod.rs) + regras por domínio (world/*.rs) · comandos de jogador             │
                │ (commands.rs) · saves FAZ1 (save.rs) · catálogo de tiles (tiles.rs) · mina,             │
                │ culinária, progressão, NPCs · sprites gerados por código (hd2d_sprites.rs)              │
                └───────────────▲──────────────────────────────────────────────▲───────────────────────────┘
                                │ uma única instância de Game                  │ export_save()/from_save()
┌───────────────────────────────┴──────────── crates/cozy_hd2d ────────────────┴───────────────────────────┐
│ sim.rs          SimResource{game, epoch}, UiState, Hover, entrada (camadas), passo da simulação           │
│ ui/mod.rs       paleta, widgets, UiButton/camadas de ponteiro, ícones (itens, retratos, glifos), escala,  │
│                 telemetria de quadros                                                                    │
│ ui/hud.rs       HUD (status, barra de ferramentas, hotbar, toast, dica, pesca, overlay de desempenho)     │
│ ui/screens.rs   título, slots, criação, pausa, resumo da manhã, diálogo, lojas, cozinha, mochila,         │
│                 habilidades, decoração, moradores, mapa, elevador da mina, confirmações, autosave          │
│ persistence.rs  SaveStore: 3 slots, índice, arquivos (desktop) / localStorage (web) / memória (testes)    │
│ scene/          um construtor por família de mapa + cache por SceneKey                                   │
│   mod.rs        SceneKey, SceneCache, manage_scene, oclusão, efeitos (fumaça, fonte, vaga-lumes)          │
│   ground.rs     relevo e água derivados dos tiles (tiles andáveis sempre em Y = 0)                        │
│   kit.rs        kit modular de props (árvores, arbustos, cercas, postes, janelas, telhados…)              │
│   farm.rs town.rs interior.rs (7 interiores) mountain.rs mine.rs (100 andares, 4 biomas)                  │
│ actors.rs       câmera, jogador (+ silhueta através de oclusores), NPCs, animais, culturas, obstáculos,    │
│                 estruturas/decorações, ovos, props da mina, grama, splat do terreno, retícula, pesca,    │
│                 chuva                                                                                    │
│ pixelart/       sprites em camadas desenhados por código: esqueleto 3D, ferramentas, 19 clipes,           │
│                 visuais dos moradores, animais, culturas e obstáculos (VISUAL_UPGRADE.md)                 │
│ animator.rs     clipe do jogador a partir de eventos da simulação, portão de impacto, partículas          │
│ ambience.rs     partículas de estação e chuva (pool fixo ancorado no mundo)                               │
│ lighting.rs     sol/céu por horário, perfis Exterior/Interior/Mina, chuva, luzes noturnas, grading        │
│ materials.rs    materiais compartilhados, TerrainMaterial (splat), água, vento, raio-X (silhueta)         │
│ audio.rs        SFX da fila da simulação + ambiência por área (tons sintetizados, sem assets)             │
│ showcase.rs     fazenda de demonstração, tour de capturas, benchmark e soak (apenas com flags)            │
│ journey.rs      jornada de 58 passos no executável real, por toques e teclas injetados (`--journey`)      │
│ warmup.rs       pré-aquecimento das pipelines atrás do painel de carregamento (`--no-warmup`)             │
└──────────────────────────────────────────────────────────────────────────────────────────────────────────┘
```

## Fluxo de um quadro (Update, encadeado)

1. **UI** — `drive_warmup` (só no início, enquanto o painel “Preparando os gráficos” está na
   tela) → `record_frame_time` → `ui_scale_system` → `ui_pointer_system` (mouse clica ao pressionar;
   toque dispara ao levantar ou rola ao arrastar) → `ui_scroll_system` → `menu_keys` →
   `apply_actions` → `import_picked_saves` (arquivo escolhido no seletor do navegador). A UI marca `cursor_over_ui` / `click_consumed`; botões enfileiram
   `Action`s que só então alteram `Game` ou o `SaveStore`.
2. **Mundo** — `update_hover` (raio do cursor contra o plano `Y = 0`, `Game::click_target`) →
   `gameplay_input` → `step_simulation` → `autosave_system` → `save_on_close`.
3. **Cena** — `manage_scene` reconstrói (ou reaproveita do cache) a cena de `SceneKey::of(&game)`.
4. **Sincronização** — `sync_*` lê `Game` e atualiza entidades somente quando o dado de origem muda
   (assinaturas por hash).
5. **Apresentação** — câmera, efeitos, iluminação, áudio, HUD, overlay de telas, automação.

## Princípios

* **Uma simulação.** O HD-2D nunca duplica regra de jogo: lojas, diálogos, culinária, mina,
  decoração, sono e saves chamam a API pública de `Game` (a mesma que o `web/app.js` usa via WASM).
* **Mapa vem do `Game`.** `Game::map`, `map_dims`, `get_tile`, `is_solid`, `click_target`
  definem cena, câmera, colisão e alvo do clique. Não existe mais `FARM_W/FARM_H` fixo em
  câmera/picking nem transição forçada para a Fazenda.
* **O que o jogador vê é o que acontece.** A retícula mostra exatamente o tile que o clique
  afetará; clique fora do alcance não age em outro tile (retícula fica vermelha).
* **Entrada em camadas.** Confirmação (camada 2) > overlay/painel (1) > HUD (0) > mundo. Um
  clique consumido pela UI nunca chega ao mundo (corrige o clique da hotbar que também usava a
  ferramenta). Perda de foco zera movimento e pesca.
* **Telas reconstruídas por assinatura.** O overlay só é reconstruído quando o hash do estado
  relevante muda (como o `lastModalSignature` do 2D) — modais não são apagados a cada quadro.
* **Cenas em cache.** `SceneCache` guarda a geometria por `SceneKey` (mapa, estação, andar/semente
  da mina, variante da casa). Carregar outro save incrementa `SimResource.epoch`, que limpa o cache.
* **Materiais compartilhados.** Uma família de materiais por cena; cores em vertex color; luzes
  noturnas e materiais emissivos só mudam quando a chave quantizada de iluminação muda.

## Persistência

`SaveStore` (resource) com três backends:

| Backend | Onde | Uso |
|---|---|---|
| `Files(dir)` | `%APPDATA%\FazendinhaValeVerde\hd2d` (ou `--save-dir`) | executável desktop |
| `Browser` | `localStorage`, prefixo `fazendinha_hd2d_v1:` | navegador |
| `Memory` | RAM | testes, `--showcase`, captura e benchmark (nunca toca saves reais) |

* Índice textual `HD2D-SLOTS 1` com perfis (id, nome, slot, data) e o ativo.
* Gravação desktop: arquivo temporário + rename atômico, cópia anterior em `.bak`; leitura com
  fallback para o `.bak` se o principal estiver corrompido. Nesse caso o texto danificado é
  guardado em `<chave>.corrupt` (só se ainda não houver um) e a lista de espaços mostra o motivo
  (`SlotInfo::problem`, `SlotInfo::from_backup`); um save inválido nunca é apagado nem
  sobrescrito automaticamente, e um espaço danificado não impede os outros de abrir.
* Conteúdo dos saves: texto `FAZ1` gerado por `Game::export_save()` e lido por `Game::from_save()` — o mesmo formato do jogo 2D.
* Importação **explícita**: saves do jogo 2D (`fazendinha_profiles_v2`,
  `fazendinha_profile_save_v2_*`, `fazendinha_vale_verde_save_v1`) são copiados para o namespace
  HD-2D; os originais nunca são alterados. No desktop, arquivos `.faz` em `importar/` são
  importados e movidos para `importados/`. Exportação: `exportados/<nome>-<data>.faz` (desktop) ou
  download (web).
* Autosave: troca de dia, a cada 20 s de jogo, depois de cozinhar/desbloquear/criar/decorar/
  reformar/usar o elevador; ao fechar a janela; antes de trocar de save ou voltar ao menu.
* Navegador: a cada 1 s o jogo prepara em memória as gravações que `save_active` faria; a página
  as grava em `pagehide`/`visibilitychange` via `hd2d_flush_exit_save()` (o loop do Bevy não roda
  com a aba oculta). Qualquer mudança nos saves descarta a cópia preparada.
* O índice só cai no `index.bak` se o principal faltar ou estiver ilegível — um índice válido e
  vazio (última fazenda apagada) é respeitado.

## Cenas

| Mapa | Construtor | Iluminação |
|---|---|---|
| Fazenda | `scene/farm.rs` | Exterior |
| Vila Mineral | `scene/town.rs` | Exterior |
| Casa, Armazém, Rancho, Ferraria, Taverna, Celeiro, Galinheiro | `scene/interior.rs` | Interior |
| Montanha | `scene/mountain.rs` | Exterior |
| Mina (100 andares, 4 biomas) | `scene/mine.rs` + `actors::sync_mine_props` | Mina |

Tiles andáveis ficam em `Y = 0` (teste `walkable_tiles_stay_flat_on_every_outdoor_map`), então o
raio do cursor, a base dos sprites e a colisão da simulação concordam exatamente.

## Plataformas

* Desktop: `cargo run --release` (Vulkan/DX12 via wgpu). Perfil gráfico `Desktop`.
* Web: `build-web.ps1` → `wasm-bindgen` → `web/` (WebGPU). Perfil `Web` (sombras e grama mais
  leves). `?profile=desktop` força o perfil completo.
* Flags: `--dev`/`?dev=1` (atalhos de desenvolvedor), `--showcase`/`?showcase=1`,
  `--capture <dir>`, `--benchmark <json>`/`?bench=1` (`--bench-seconds N`), `--soak-seconds N`
  (com `--benchmark`: só transições de mapas e andares da mina, para medir vazamento),
  `--journey <dir>`, `--show-perf`/`?perf=1`, `--save-dir <dir>`, `--width/--height/--vsync`.

## Jornada (`journey.rs`)

Roda o jogo real e o dirige por mensagens de entrada do Bevy, como um jogador:

* **Toques** (`TouchInput`) no centro de botões (`UiButton`) — só se visível, habilitado e dentro
  do recorte do painel — e em pontos do mundo projetados pela câmera (tiles, animais, moradores).
* **Teclas** (`KeyboardInput`) para W/A/S/D (andar por caminho em largura sobre `Game::is_solid`,
  desviando de moradores e animais e recuando quando um morador para educadamente na passagem),
  E, Esc, Espaço (pesca) e para digitar o nome da fazenda.
* Cada passo confere o resultado no `Game`, na UI, na cena (`SceneKey`, sprites de animais) e em
  disco (reabrindo a pasta de saves). Relatório: `journey.json` + captura de cada passo.
