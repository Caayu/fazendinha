# Estado Atual, Limitações Conhecidas e Próximos Passos (Handoff)

## 1. Estado Atual da Branch `experiment/cozy-hd2d`

- **Branch ativa:** `experiment/cozy-hd2d` (sincronizada com `origin/experiment/cozy-hd2d`, sem worktrees auxiliares pendentes).
- **Branch `main`:** completamente intocada em `1e7dbc9` (nenhum `merge` realizado e nenhuma publicação disparada no GitHub Pages).
- **Entregáveis prontos e validados:**
  1. Núcleo [`fazendinha_wasm`](../../../../Cargo.toml) exposto como biblioteca `rlib` sem regressões na versão 2D (`web/` permanece 100% funcional).
  2. Extrator de sprites RGBA transparentes em [`src/hd2d_sprites.rs`](../../../../src/hd2d_sprites.rs).
  3. Aplicação completa **Cozy HD-2D** em [`crates/cozy_hd2d/`](../../../../crates/cozy_hd2d/Cargo.toml) compilando e executando nativamente no **Windows** e no navegador via **WebAssembly + WebGPU**.
  4. Capturas comparativas e métricas reais documentadas nesta pasta.

---

## 2. Registro de Origem e Licenciamento de Recursos

Nenhum modelo 3D, textura, fonte ou áudio externo com restrição comercial foi incorporado ao repositório:

| Recurso | Origem | Licença |
| :--- | :--- | :--- |
| Modelos 3D (casa, celeiro, galinheiro, poço, cercas, árvores, terreno) | Geração procedural própria em [`crates/cozy_hd2d/src/meshes.rs`](../../../../crates/cozy_hd2d/src/meshes.rs) | Próprio do projeto |
| Sprites de personagem, culturas, animais e ícones | Reaproveitamento procedural próprio de [`src/render.rs`](../../../../src/render.rs) via [`src/hd2d_sprites.rs`](../../../../src/hd2d_sprites.rs) | Próprio do projeto |
| Shaders de terreno, água e vento | Autoria própria em [`crates/cozy_hd2d/assets/shaders/`](../../../../crates/cozy_hd2d/assets/shaders/) | Próprio do projeto |
| Síntese sonora pastoral e SFX | Síntese procedural via `bevy::audio::Pitch` em [`simulation.rs`](../../../../crates/cozy_hd2d/src/simulation.rs) | Próprio do projeto |
| Tipografia HUD | Descoberta nativa de fonte do SO no Desktop (`system_font_discovery`) e `FiraMono-subset` embutida pela Bevy no WASM | SIL OFL 1.1 (FiraMono via Bevy) / Nativo do SO |
| Engine e crates auxiliares (`bevy 0.20.1`, `wgpu 30.0.2`, `wasm-bindgen 0.2.130`) | Crates oficiais via `crates.io` | MIT OR Apache-2.0 |

---

## 3. Limitações Conhecidas do Escopo Experimental

1. **Escopo geográfico concentrado na Fazenda externa (`MapId::Farm`):** conforme definido para o experimento, tentar atravessar a saída leste para a Vila Mineral mantém o jogador na fazenda com aviso contextual, e interagir com a porta da casa executa diretamente o descanso noturno (`advance_day`) para demonstrar o crescimento das lavouras.
2. **Modais avançados ainda não portados para Bevy UI:** lojas, diálogos de romance, culinária, árvore de habilidades e minigame de pesca permanecem completos na simulação `Game` e na versão web 2D, mas ainda não possuem janelas equivalentes na UI 3D.
3. **Áudio atmosférico sintetizado:** os efeitos de ferramentas e a melodia campestre utilizam tons puros `Pitch` para portabilidade imediata Desktop + WASM sem peso de *assets*; uma versão comercial se beneficiará de gravações acústicas e ambiência natural (pássaros, riacho, vento) em OGG.
4. **Aquecimento assíncrono inicial de shaders (~1,5–3,0s):** na abertura, os pipelines PBR/WESL compilam em paralelo; no navegador a tela de carregamento cobre essa etapa.

---

## 4. Próximos Passos Recomendados (Caso Aprovada a Migração)

1. **Aprovar arquitetura híbrida modular (`.glb` + procedural):** manter terreno, canteiros, água e vento procedurais, adicionando suporte a kits `.glb` no Blender para acelerar a construção da Vila Mineral e dos interiores.
2. **Portar Vila Mineral (`MapId::Town`) e os 9 NPCs:** reaproveitar `render_npc_sprite` já pronto em `src/hd2d_sprites.rs` para dar vida imediata aos moradores e romances no espaço 3D.
3. **Unificar persistência dos 3 slots de save:** conectar `export_save` / `import_save_buf` ao armazenamento local da versão HD-2D, permitindo abrir saves antigos da versão 2D diretamente no mundo 3D.
4. **Substituir a camada de áudio temporária:** integrar trilha rural autoral e sons orgânicos de passos na grama/terra, regador e riacho.
