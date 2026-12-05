# Próximas tarefas

Ordenadas por impacto. Nenhuma bloqueia a validação manual; todas estão fora do que foi
verificado automaticamente nesta entrega.

| # | Tarefa | Por quê | Onde |
|---|---|---|---|
| 1 | **Validação manual do usuário** jogando o executável e o navegador (lista em HANDOFF.md) | Critério de aprovação final da especificação | — |
| 2 | ~~Rolagem de painéis por arrastar o dedo (OPEN-03)~~ | Feito (BUG-28). Falta só conferir numa tela de toque real e no navegador | — |
| 3 | ~~Importar `.faz` no navegador com `<input type=file>` (OPEN-02)~~ | Feito (BUG-30) | — |
| 4 | ~~Pré-aquecer pipelines/shaders~~ — feito (BUG-31). Resta: encurtar o painel no navegador (7,8 s) | Compilar primeiro só o que o título e a primeira cena usam e o resto em segundo plano; investigar por que `farm_zoomed_out` leva 1,9 s sem pipeline nova | `warmup.rs` |
| 4b | Confirmar OBS-02 (quadros de ~1 s no Chrome) com a janela em primeiro plano, sem automação | Separar limitação da aba de travada do jogo | `?bench=1` |
| 5 | Reduzir o `.wasm` (63,7 MB) | Tempo do primeiro carregamento no navegador | `opt-level = "z"`/`wasm-opt -Oz` só no perfil web; `strip` faz o `wasm-bindgen` avisar que remove a seção `target_features` (inofensivo, mas convém usar `strip = "debuginfo"` no perfil web) |
| 6 | Decidir a parada educada dos moradores numa porta (OBS-01) | Karen para na frente do Armazém; se o jogador esperar colado, ninguém anda | Núcleo (`world.rs`), afeta também o 2D — decisão de design do usuário |
| 7 | Medir em hardware modesto (GPU integrada, notebook) | A especificação proíbe declarar compatibilidade sem medir; só a RX 7700 XT foi medida | `--benchmark` + `bench.ps1` / `?bench=1` |
| 8 | Teste de imersão longo no navegador (memória do processo da aba) | O soak foi no desktop; no navegador só a sessão de benchmark | Chrome Task Manager durante `?bench=1` repetido |
| 9 | Investigar o crescimento de memória por quadro no Vulkan (OPEN-04) | Com FPS sem limite a memória sobe ~1,4 MB/min; no DX12 e com vsync estabiliza | Comparar versões do wgpu/driver; `WGPU_BACKEND=dx12` como contorno a medir |
| 10 | Script `build-web.ps1` no Windows PowerShell 5.1 | `cargo` escreve progresso no stderr e o `$ErrorActionPreference = 'Stop'` aborta | Trocar por `& cargo ... 2>&1 \| Out-Host` ou `$PSNativeCommandUseErrorActionPreference` |
| 11 | Validação visual do upgrade de arte (VISUAL_UPGRADE.md) jogando | Só o usuário aprova a arte; dizer o que ainda parece de protótipo | HANDOFF.md item 12 |
| 12 | Tornar a jornada imune a animais no caminho | Numa de três execuções uma galinha parada fez o passo 14 esgotar o tempo | `journey.rs`: afastar os animais da porta antes do passo ou aumentar o desvio |
| 13 | Obstáculos com cor de inverno; copa das árvores menos facetada de perto | Mato/flores ficam verdes na neve; tufos ainda mostram facetas | `pixelart/crops.rs` (estação no `render_obstacle`); `meshes.rs::push_foliage_lobe` |
| 14 | Medir o upgrade de arte no navegador e em GPU modesta | Só a RX 7700 XT (desktop) foi medida nesta rodada | `?bench=1`, `--benchmark` |

