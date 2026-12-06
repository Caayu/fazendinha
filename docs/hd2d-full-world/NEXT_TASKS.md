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
| 10 | Script `build-web.ps1` no Windows PowerShell 5.1 | `cargo` escreve progresso no stderr e o `$ErrorActionPreference = 'Stop'` aborta. (O código de saída já é conferido desde o AUD-06; falta o caso do stderr) | Trocar por `& cargo ... 2>&1 \| Out-Host` ou `$PSNativeCommandUseErrorActionPreference` |
| 11 | Validação visual do upgrade de arte (VISUAL_UPGRADE.md) jogando | Só o usuário aprova a arte; dizer o que ainda parece de protótipo | HANDOFF.md item 12 |
| 12 | ~~Tornar a jornada imune a animais no caminho~~ | Corrigido na causa (D-27), não na jornada: animais saem das portas e dão passagem; 10 cenários em `src/world/traffic_tests.rs` | — |
| 13 | ~~Obstáculos com cor de inverno; copa menos facetada~~ | Feito (D-29). Falta a sua aprovação visual (vídeos `15_estacao_*` e comparações em `evidence/stabilization/vegetation/`) | — |
| 14 | Medir em GPU modesta | O navegador foi medido nesta rodada (TEST_REPORT §1c); GPU modesta continua sem medição — BLOCKED por falta de hardware | `?bench=1`, `--benchmark` |
| 15 | Copa das árvores de perto (zoom 7) | Menos facetada, mas os tufos ainda aparecem como volumes separados de muito perto | `meshes.rs::push_crown_puff` (peso da normal do volume) |
| 16 | Jornada com mais execuções seguidas no CI | 10 de 10 aqui (duas séries de 5); uma suíte noturna mostraria intermitências raras | `--journey` em lote, comparar `journey.json` |
| 17 | **Decidir:** culturas no inverno | O núcleo (igual no jogo 2D) deixa qualquer cultura crescer em qualquer estação, então os canteiros continuam verdes na neve (vídeo `15_estacao_inverno`). Mudar isso é regra de jogo nova — fora do escopo da estabilização. Opções: culturas murcham na troca de estação; só plantar na estação certa; ou manter (estufa implícita) | `src/world/calendar.rs::advance_day`, `CropKind::def` |
| 18 | **Decidir as regras pendentes da auditoria** (D-1 a D-9) | Os achados objetivos foram corrigidos; sobram decisões de equilíbrio e regra: ritmo do cocho (D-1, muda a economia), limite da ração na mão, horário de recolher, o que salvar de `rng`/`total_earned`, mochila cheia nas recompensas automáticas, relógio dos shaders, atalhos durante a pesca, namoro sendo casado | BUG_REGISTRY.md, "Decisões pendentes" |
| 19 | ~~`cargo fmt` num commit só de formatação~~ | Feito (`e58ea10`, provado por `verify-comment-only --fmt`); o CI confere `cargo fmt --check` | — |
| 20 | ~~Dividir as funções muito grandes~~ — feito para `draw_tile`, `Game::render`, `build_maps` e `scene::farm::build`, com testes dourados. `tick` (198 linhas) ficou inteiro: a ordem das etapas dentro dele é o próprio contrato (ver 04-SIMULATION) e a divisão não traria benefício concreto agora | Dividir só quando um sistema novo precisar mexer numa etapa | `src/world/tick.rs` |
| 21 | ~~Recompilar e versionar `web/fazendinha.wasm`~~ — feito; repetir sempre que o núcleo mudar, antes de levar a branch à `main` | O `pages.yml` publica `web/` como está; sem o binário novo, o 2D publicado não recebe as correções do núcleo (saves, inventário, cocho, animação). Os testes JS passam com o binário novo e com o versionado | `npm run build`, depois commit só do binário |
| 22 | Validar jogando as correções visíveis | Cocho esvaziando (D-1), avisos de mochila cheia, carinho por clique, save danificado no menu (HD-2D) e troca de fazenda com save inválido (2D) | HANDOFF.md, roteiro |
| 23 | Achados visuais AUD-17 a AUD-22 e AUD-25 | Pedem ver o resultado: ordenação por profundidade no 2D (`render_entities`), normais de `push_beam`/`push_cascade`, sombra das copas, espelhamento de sprites, degraus da mina | BUG_REGISTRY.md |
| 24 | Ponte WASM para tabelas do núcleo no 2D | `web/app.js` copia `CROPS`, custos e rótulos de ferramenta (AUD-15); Living Economy com preço dinâmico exige ler do núcleo | `src/wasm_api.rs` (JSON de catálogo), `web/app.js` |
| 25 | Rolagem por camada e "salvo há N min" no HD-2D (resto do AUD-23) | Rolar sobre um prompt rola a janela de trás; o texto relativo envelhece porque não entra na assinatura do overlay | `ui/mod.rs`, `ui/screens.rs` |
