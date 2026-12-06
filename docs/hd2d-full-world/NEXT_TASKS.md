# Próximas tarefas

Ordenadas por impacto. Nenhuma bloqueia a validação manual; todas estão fora do que foi
verificado automaticamente nesta entrega.

| # | Tarefa | Por quê | Onde |
|---|---|---|---|
| 1 | **Validação manual do usuário** jogando o executável e o navegador (lista em HANDOFF.md) | Critério de aprovação final da especificação | — |
| 2 | ~~Rolagem de painéis por arrastar o dedo (OPEN-03)~~ | Feito (BUG-28). Falta só conferir numa tela de toque real e no navegador | — |
| 3 | ~~Importar `.faz` no navegador com `<input type=file>` (OPEN-02)~~ | Feito (BUG-30) | — |
| 4 | ~~Pré-aquecer pipelines/shaders~~ — feito (BUG-31). Resta: encurtar o painel no navegador (7,8 s) | Compilar primeiro só o que o título e a primeira cena usam e o resto em segundo plano; investigar por que `farm_zoomed_out` leva 1,9 s sem pipeline nova | `warmup.rs` |
| 4b | Confirmar OBS-02 (quadros de ~1 s no Chrome) com a janela em primeiro plano, sem automação | Separar limitação da aba de travada do jogo. Na estabilização apareceu de novo nas duas versões (até um quadro de 46,9 s), e o primeiro carregamento da versão atual travou uma vez com o Chrome em segundo plano (sem erro; a recarga carregou) | `?bench=1`, TEST_REPORT §1c |
| 5 | Reduzir o `.wasm` (63,7 MB) | Tempo do primeiro carregamento no navegador | `opt-level = "z"`/`wasm-opt -Oz` só no perfil web; `strip` faz o `wasm-bindgen` avisar que remove a seção `target_features` (inofensivo, mas convém usar `strip = "debuginfo"` no perfil web) |
| 6 | ~~Decidir a parada educada dos moradores numa porta (OBS-01)~~ | Resolvido por D-27: dentro das faixas das portas ninguém para pelo jogador, e quem é empurrado dá um passo de lado. **Muda também o jogo 2D** (mesmo núcleo): confirmar jogando que o comportamento agrada | `src/traffic.rs` |
| 7 | Medir em hardware modesto (GPU integrada, notebook) | A especificação proíbe declarar compatibilidade sem medir; só a RX 7700 XT foi medida | `--benchmark` + `bench.ps1` / `?bench=1` |
| 8 | Teste de imersão longo no navegador (memória do processo da aba) | O soak foi no desktop; no navegador só a sessão de benchmark | Chrome Task Manager durante `?bench=1` repetido |
| 9 | Investigar o crescimento de memória por quadro no Vulkan (OPEN-04) | Com FPS sem limite a memória sobe ~1,4 MB/min; no DX12 e com vsync estabiliza | Comparar versões do wgpu/driver; `WGPU_BACKEND=dx12` como contorno a medir |
| 10 | Script `build-web.ps1` no Windows PowerShell 5.1 | `cargo` escreve progresso no stderr e o `$ErrorActionPreference = 'Stop'` aborta | Trocar por `& cargo ... 2>&1 \| Out-Host` ou `$PSNativeCommandUseErrorActionPreference` |
| 11 | Validação visual do upgrade de arte (VISUAL_UPGRADE.md) jogando | Só o usuário aprova a arte; dizer o que ainda parece de protótipo | HANDOFF.md item 12 |
| 12 | ~~Tornar a jornada imune a animais no caminho~~ | Corrigido na causa (D-27), não na jornada: animais saem das portas e dão passagem; 10 cenários em `src/world/traffic_tests.rs` | — |
| 13 | ~~Obstáculos com cor de inverno; copa menos facetada~~ | Feito (D-29). Falta a sua aprovação visual (vídeos `15_estacao_*` e comparações em `evidence/stabilization/vegetation/`) | — |
| 14 | Medir em GPU modesta | O navegador foi medido nesta rodada (TEST_REPORT §1c); GPU modesta continua sem medição — BLOCKED por falta de hardware | `?bench=1`, `--benchmark` |
| 15 | Copa das árvores de perto (zoom 7) | Menos facetada, mas os tufos ainda aparecem como volumes separados de muito perto | `meshes.rs::push_crown_puff` (peso da normal do volume) |
| 16 | Jornada com mais execuções seguidas no CI | 10 de 10 aqui (duas séries de 5); uma suíte noturna mostraria intermitências raras | `--journey` em lote, comparar `journey.json` |
| 17 | **Decidir:** culturas no inverno | O núcleo (igual no jogo 2D) deixa qualquer cultura crescer em qualquer estação, então os canteiros continuam verdes na neve (vídeo `15_estacao_inverno`). Mudar isso é regra de jogo nova — fora do escopo da estabilização. Opções: culturas murcham na troca de estação; só plantar na estação certa; ou manter (estufa implícita) | `src/world/calendar.rs::advance_day`, `CropKind::def` |
| 18 | **Decidir os achados da auditoria** (AUD-01 a AUD-25) | Nada foi corrigido na reorganização educacional, porque são mudanças de regra. Começar por AUD-01 (pânico ao listar um save corrompido) e AUD-03 (itens perdidos com a mochila cheia); AUD-07 (cocho que nunca esvazia) muda o equilíbrio do jogo | BUG_REGISTRY.md, seção "Achados da auditoria educacional" |
| 19 | `cargo fmt` num commit só de formatação | A base não está formatada (304 trechos no núcleo e 974 no HD-2D); formatar junto com outra mudança esconderia o diff. `verify-comment-only` prova que os tokens não mudaram | Raiz e `crates/cozy_hd2d` |
| 20 | Dividir as funções muito grandes, uma por vez e com teste antes | `node tools/doc-coverage.mjs` lista as que passam de 80 linhas de código: `draw_tile` (613), `scene/farm.rs::build` (594), `render` 2D (360), `build_maps` (307), `import_save_unchecked` (273), `tick` (198). Não foram divididas nesta rodada para não arriscar comportamento sem as jornadas | `src/render/`, `src/world/`, `src/save.rs`, `crates/cozy_hd2d/src/scene/` |
