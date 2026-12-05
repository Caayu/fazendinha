# Próximas tarefas

Ordenadas por impacto. Nenhuma bloqueia a validação manual; todas estão fora do que foi
verificado automaticamente nesta entrega.

| # | Tarefa | Por quê | Onde |
|---|---|---|---|
| 1 | **Validação manual do usuário** jogando o executável e o navegador (lista em HANDOFF.md) | Critério de aprovação final da especificação | — |
| 2 | Rolagem de painéis por arrastar o dedo (OPEN-03) | Em telas de toque pequenas, conteúdo abaixo da dobra (mochila 24 espaços em 1024×640, listas longas) só rola com roda do mouse | `ui/mod.rs::ui_scroll_system` |
| 3 | Importar `.faz` no navegador com `<input type=file>` (OPEN-02) | Hoje é `prompt()` com o texto colado | `web/index.html` + `persistence.rs` |
| 4 | Pré-aquecer pipelines/shaders no carregamento | No navegador o primeiro quadro leva até 2,1 s (OPEN-05); no desktop, o início e a primeira combinação nova (primeira noite) levam 60–220 ms (PERFORMANCE.md, “aquecimento”) | `materials.rs`/`lighting.rs`: renderizar um quadro fora da tela com noite+chuva durante o título |
| 5 | Reduzir o `.wasm` (63,7 MB) | Tempo do primeiro carregamento no navegador | `opt-level = "z"`/`wasm-opt -Oz` só no perfil web; `strip` faz o `wasm-bindgen` avisar que remove a seção `target_features` (inofensivo, mas convém usar `strip = "debuginfo"` no perfil web) |
| 6 | Decidir a parada educada dos moradores numa porta (OBS-01) | Karen para na frente do Armazém; se o jogador esperar colado, ninguém anda | Núcleo (`world.rs`), afeta também o 2D — decisão de design do usuário |
| 7 | Medir em hardware modesto (GPU integrada, notebook) | A especificação proíbe declarar compatibilidade sem medir; só a RX 7700 XT foi medida | `--benchmark` + `bench.ps1` / `?bench=1` |
| 8 | Teste de imersão longo no navegador (memória do processo da aba) | O soak foi no desktop; no navegador só a sessão de benchmark | Chrome Task Manager durante `?bench=1` repetido |
| 9 | Investigar o crescimento de memória por quadro no Vulkan (OPEN-04) | Com FPS sem limite a memória sobe ~1,4 MB/min; no DX12 e com vsync estabiliza | Comparar versões do wgpu/driver; `WGPU_BACKEND=dx12` como contorno a medir |
| 10 | Script `build-web.ps1` no Windows PowerShell 5.1 | `cargo` escreve progresso no stderr e o `$ErrorActionPreference = 'Stop'` aborta | Trocar por `& cargo ... 2>&1 \| Out-Host` ou `$PSNativeCommandUseErrorActionPreference` |
