# Status — Cozy HD-2D, mundo completo

Branch `feat/cozy-hd2d-full-world` (base `experiment/cozy-hd2d` @ `619b008`). Nada enviado,
mesclado ou publicado; a `main` não foi tocada. **A aprovação final é a validação do usuário
jogando** — este documento resume só o que foi verificado automaticamente e com evidência.

## Rodada de correções e arquitetura (mais recente)

Base: `1022ca8` (os 35 commits sobre `e83961f` preservados); commits locais a partir de
`bcc8773`, todos sem push. Nada novo do roteiro foi implementado (a Living Agriculture não começou).

* **Bugs (BUG_REGISTRY, tabela "Classificação e estado"):** os 25 achados AUD foram classificados
  por severidade, impacto, causa raiz, risco de dados, risco de roteiro, complexidade e
  dependências. **Corrigidos:** AUD-01, 02, 03, 05, 06, 07, 08, 10, 11, 12, 14, 16 e 24.
  **Parciais:** AUD-04, 15 e 23. **Dependem de regra (D-1 a D-9, com alternativas):** AUD-09, 13,
  20 e partes de 04/07/24. **Pendentes de validação visual:** AUD-17, 18, 19, 21, 22 e 25.
* **Saves:** leitura `FAZ1` estrita, por seção, que nunca entra em pânico (400 mutações
  aleatórias + cortes em todas as posições no teste); o jogo atual só é trocado se o save inteiro
  for válido; save danificado aparece no menu com o motivo, a cópia `.bak` é usada e o texto
  danificado fica guardado em `.corrupt` — nada é apagado ou sobrescrito automaticamente.
* **Inventário:** `add_items` tudo-ou-nada; nenhuma ação consome recurso, energia ou ouro sem
  espaço para o resultado (colheita, mineração, pesca, baús, ordenha, tosquia, machado, foice).
* **Arquitetura:** `draw_tile` (camadas piso/objeto), `Game::render` (5 etapas), `build_maps` (um
  mapa por função) e `scene::farm::build` (seções da cena) divididos sem mudar um pixel, um tile
  ou um vértice — provado por testes dourados de hash capturados antes. Regras repetidas
  centralizadas no núcleo (rótulos de nível, preços, capacidade, reforma, bônus da refeição,
  pasto).
* **Qualidade:** `cargo fmt` num commit só, provado por `verify-comment-only --fmt`; Clippy com
  **zero avisos** nos dois crates (corrigidos na origem; 5 `allow` justificados nas primitivas de
  desenho); `tools/check-docs.mjs` (links + cobertura) no `npm run check:docs` e no novo
  `.github/workflows/quality.yml`, que só verifica (sem publicação).
* **Verificado nesta rodada (todos com limite de tempo, ~4 min no total):** `cargo fmt --check`
  (2 crates), `cargo check` nativo e `wasm32-unknown-unknown` (2 crates), `cargo clippy
  --all-targets -D warnings` (2 crates), testes do núcleo 57/57, testes do HD-2D 51/51, testes JS
  do 2D 7/7 (com o `.wasm` recompilado do código atual e também com o `.wasm` versionado),
  `check-docs` OK.
* **Não executado (fora do orçamento ou proibido nesta rodada):** jornadas completas, séries de
  10 execuções, benchmarks, medições longas no Chrome, vídeos e capturas de todos os mapas.
  Nenhuma correção visual foi feita sem poder ver o resultado.
* **Binário do 2D:** `web/fazendinha.wasm` foi recompilado do núcleo atual e versionado num commit
  próprio (testes JS 7/7 com ele); o `pages.yml` publica `web/` como está quando a `main` recebe
  a branch.

## Reorganização educacional

Base: `e83961f`. Objetivo: transformar o código numa referência de estudo sem mudar o jogo.
Nenhuma regra de jogo, arte ou animação mudou; nada novo foi implementado (a Living Agriculture
não começou). As decisões estruturais estão em `docs/adr/`; o curso de leitura, em
`docs/learning/`.

* **Arquitetura, sem mudar comportamento:** `world.rs` (3638 linhas) dividido por domínio em
  `src/world/`; renderizador 2D em `src/render/`; API C do WebAssembly isolada em
  `src/wasm_api.rs`; catálogo de tiles com nome (`src/tiles.rs`) usado nas regras, na geração
  dos mapas e nos dois renderizadores; `FishingMode` no lugar de 0–3; nomes para habilidades e
  nós da árvore; uma só definição de "o que está sob o clique" e de "modal aberto", usada pelo
  2D e pelo HD-2D.
* **Prova de equivalência:** `tools/verify-comment-only.mjs` compara a sequência de tokens antes
  e depois (comentários ignorados; `--consts` expande constantes novas para provar a troca de
  número por nome). Rodou em todos os commits de documentação e de nomes.
* **Rust idiomático:** avisos do clippy, antes da limpeza desta rodada → depois: núcleo 35 → 7,
  HD-2D 27 → 2. Os restantes são de estilo e deliberados (laços por índice em tabelas paralelas,
  funções do rasterizador 2D com muitos argumentos).
* **Documentação** (`node tools/doc-coverage.mjs`, base → agora): funções Rust com `///`
  37,4 % → 100 %; campos 14,0 % → 100 %; structs 32,4 % → 100 %; constantes 14,9 % → 99,7 %;
  testes 13,3 % → 100 %; funções JS 2,9 % → 100 %; shaders 0 % → 100 %; arquivos com
  documentação de módulo 46/69 → 86/86. Algoritmos com passos, complexidade e alternativas;
  matemática e gráficos explicados; shaders com estágio, bindings e equivalentes HLSL/Unreal.
* **Achados da auditoria:** 25 grupos registrados em BUG_REGISTRY (AUD-01 a AUD-25), nenhum
  corrigido naquela rodada (são mudanças de regra; a rodada seguinte corrigiu os objetivos). Os mais sérios: pânico ao listar um save corrompido
  (AUD-01) e itens perdidos com a mochila cheia (AUD-03).
* **Testes:** núcleo 40/40; jogo 2D 7/7 (com o `.wasm` recompilado do código atual, sem
  commitar o binário); HD-2D 48/48; `cargo check --target wasm32-unknown-unknown` nos dois
  crates; clippy sem avisos de documentação; nenhum doctest quebrado.
* **Não executado, de propósito:** jornadas, benchmarks, vídeos e capturas (a tarefa proibia
  repeti-los; nenhuma mudança desta rodada altera código de jogo além de nomes e da limpeza do
  clippy, ambos verificados) e `cargo fmt` (a base não está formatada; ver NEXT_TASKS #19).

## Estabilização

Base: o upgrade visual (`e4a1520`/`ba9f27c`), preservado. Detalhes em TEST_REPORT §1c e
DECISIONS D-27 a D-31.

* **Portas e passagens:** animais saem da frente das portas e dão passagem. Um animal
  encaixotado por outros pede passagem em cadeia. Moradores não param nas portas. Colisões
  mantidas; nenhum teletransporte. 12 cenários de convivência e 3 testes de unidade novos no
  núcleo (zonas, passo de lado, determinismo).
* **Animações:** os 19 clipes foram auditados contra a simulação: um clipe, um impacto e uma
  cobrança por ação. Corrigido: fazer carinho com o balde ou a tesoura na mão mostrava a ordenha
  ou a tosquia.
* **Vegetação:** obstáculos e copas coerentes com a estação, e copas menos facetadas.
  **Limitação:** as culturas crescem em qualquer estação (regra do núcleo; NEXT_TASKS #17).
* **Jornada:** diagnóstico com PASS/FAIL/CASCADE e segundas tentativas relatadas com o motivo.
  Duas séries de 5 execuções seguidas: **10 × 58/58**, a série final sem nenhuma segunda
  tentativa.
* **Testes:** núcleo 39/39, HD-2D 48/48, jogo 2D 7/7.
* **Vídeos:** 15 vídeos gravados pelo próprio jogo (ferramentas, pesca, colheita, ordenha,
  carinho, portas com animais, 4 estações), com o log de eventos de cada um.
* **Navegador (base × atual, Chrome 158):** o mesmo regime (p50 8,3 ms, 120 FPS) e menos memória
  do WASM (172 → 158 MB). Os picos isolados aparecem nas duas versões e não foram separados da
  janela coberta (OBS-02). GPU modesta e memória de vídeo: BLOCKED.

## Upgrade de arte e animação

Ver VISUAL_UPGRADE.md. Fazendeiro, moradores, animais, culturas e obstáculos redesenhados em
camadas, com braços e ferramentas animados (19 clipes, impacto sincronizado com o mundo);
árvores, rochas, margens, celeiro e galinheiro mais ricos; partículas por estação e chuva;
color grading leve. Verificado: testes HD-2D 34/34, núcleo 24/24, jogo 2D 7/7; jornada 58/58
(numa de três execuções, 38/58 por um animal parado no caminho — ver TEST_REPORT §1b); 62
capturas antes/depois e 24 comparações lado a lado em `evidence/visual-upgrade/`; desempenho no
nível da versão anterior (VISUAL_UPGRADE §4). A aprovação visual é sua.

## Resumo

**Pronto para a validação manual.** O HD-2D roda o jogo inteiro — os 11 mapas, a mina de 100
andares em 4 biomas, as estações, o clima e o calendário — sobre a mesma simulação do jogo 2D, no
Windows (Vulkan) e no navegador (WebGPU).

* **Jornada no executável real:** 58/58 passos por toques, arrastes e teclas (release,
  1600×900). Vai do título ao Verão e passa por todos os mapas, todas as ligações entre eles,
  lojas (com a lista rolada pelo dedo), animais, pesca, cozinha, habilidades, decoração, reforma,
  mina, saves, redimensionamento, importação de save antigo e exclusão.
* **Navegador:** Chromium 156 e Chrome 158 com WebGPU em hardware, 14/14 verificações: novo jogo,
  cliques, salvar, gravação ao ocultar e ao sair, Continuar, importação do 2D com os originais
  intactos, redimensionamento, importar `.faz` pelo seletor de arquivo (a escolha do arquivo foi
  simulada), pré-aquecimento. Arrastar o dedo não foi verificado no navegador.
* **Testes:** núcleo 24/24, HD-2D 27/27 (inclui os 100 andares e os novos de toque e seletor),
  jogo 2D 7/7 sobre o núcleo alterado; clippy sem erros (27 avisos de estilo anteriores, nenhum no
  código desta etapa).
* **Desempenho:** desktop muito acima das metas (1440p 164–503 FPS por cena, 4K 274–325);
  navegador 120 FPS (teto da tela) a 1920×1080. Com o pré-aquecimento, nenhum quadro > 50 ms no
  desktop depois do painel de carregamento, e a entrada no jogo no Chrome passou de 2,2 s
  travado para 42 ms — ao custo de um painel de 7,8 s no navegador (1,2–2,0 s no desktop).
* **Estabilidade:** nenhum travamento ou fechamento em ~20 min de soak (Vulkan e DX12) e na jornada.
  Transições sem vazamento (contagens de assets constantes).
* **Em aberto, sem esconder:**
  * OPEN-04: memória do processo sobe por quadro no Vulkan com FPS sem limite; estável com vsync.
  * OBS-02: quadros isolados de ~1 s no Chrome, com e sem pré-aquecimento (provável limitação da
    aba sem foco; não comprovado).
  * Painel de carregamento de 7,8 s no navegador.
  * OBS-01: Karen parando na porta do Armazém.
  * Resolvidos nesta rodada: OPEN-02 (seletor de arquivo), OPEN-03 (rolar arrastando o dedo),
    OPEN-05 (travada de shaders ao entrar no jogo) — BUG-28, 30, 31; e o BUG-29, um toque perdido
    que a própria mudança do toque trouxe e a jornada pegou.
  * Hardware modesto não foi medido.

## Portões

| # | Portão | Estado | # | Portão | Estado |
|---|---|---|---|---|---|
| 1 | Novo jogo | **PASS** | 14 | Culinária | **PASS** |
| 2 | Carregamento | **PASS** | 15 | Progressão/habilidades | **PASS** |
| 3 | Salvamento | **PASS** | 16 | Decoração/reformas | **PASS** |
| 4 | 11 mapas | **PASS** | 17 | Sono/calendário | **PASS** |
| 5 | Conexões | **PASS** | 18 | Clima/estação | **PASS** |
| 6 | Interiores | **PASS** | 19 | Mina | **PASS** |
| 7 | Movimentação/colisões | **PASS** | 20 | Transições sem vazamentos | **PASS** (OPEN-04 à parte) |
| 8 | Seleção de tiles | **PASS** | 21 | Inputs bloqueados pela UI | **PASS** |
| 9 | Ferramentas/plantações | **PASS** | 22 | Saves antigos | **PASS** |
| 10 | Diálogos/lojas | **PASS** | 23 | Windows nativo | **PASS** |
| 11 | Compra de animais + visual | **PASS** | 24 | Navegador WebGPU real | **PASS** |
| 12 | Alimentação/coleta | **PASS** | 25 | Redimensionamento/resoluções | **PASS** |
| 13 | Pesca | **PASS** | | | |

Evidência de cada portão em TEST_REPORT.md §3. Nenhum BLOCKED.

## Pontuação (com base em evidência)

| Categoria | Máx. | Nota | Por quê (evidência / o que tira ponto) |
|---|---|---|---|
| Paridade de jogabilidade | 25 | **24** | Tudo pela UI na jornada e no navegador; importar `.faz` pelo seletor e rolar arrastando o dedo agora existem. Tira ponto: “Carregar outro save” pela pausa sem verificação automática; arrastar o dedo verificado no executável, não no navegador |
| Mapas | 20 | **18** | 11/11, todas as ligações percorridas, 100 andares no teste. Tira ponto: no executável real só o bioma 1 da mina foi jogado; os outros 3 foram jogados pela API do núcleo no teste e vistos em capturas |
| Qualidade visual | 20 | **17** | HD-2D em todos os mapas, estações, horários, chuva e biomas (desktop e navegador). Falta o julgamento do usuário; a mina precisou de correção de luz nesta etapa (BUG-22) |
| Estabilidade | 15 | **14** | 0 travamentos, 58/58, transições sem vazamento, travada de entrada no navegador eliminada. Tira ponto: OPEN-04 (memória por quadro no Vulkan sem limite de FPS) |
| Desempenho | 10 | **9** | Todas as metas com folga; 0 quadros > 50 ms no desktop depois do carregamento. Tiram ponto: painel de 7,8 s no navegador, OBS-02 sem explicação e hardware modesto não medido |
| Arquitetura | 5 | **5** | Uma simulação só; as correções do núcleo valem para o 2D (7/7 verdes); o HD-2D só desenha e envia comandos; o pré-aquecimento usa uma fazenda descartável e não toca em saves |
| Persistência multiplataforma | 5 | **5** | Desktop atômico com backup; navegador com gravação ao ocultar e ao sair; importação do 2D sem tocar nos originais; `.faz` pelo seletor no navegador; saves antigos |
| **Total** | **100** | **92** | **Abaixo da meta de 95** (era 90). Nenhuma regra de corte se aplica: todos os mapas presentes, nenhum recurso removido, nenhuma perda de save, nenhum travamento, nenhum teste obrigatório falho ou bloqueado, desktop e web executados |

## Onde está cada coisa

| Documento | Conteúdo |
|---|---|
| HANDOFF.md | Como rodar (desktop, navegador, testes, jornada, benchmark) e roteiro de validação manual |
| TEST_REPORT.md | Suítes, jornada passo a passo, portões com evidência, navegador |
| PERFORMANCE.md | FPS, P50/P95/P99/máx, travadas, memória, carregamento, soak, navegador |
| BUG_REGISTRY.md | BUG-01..31 com causa raiz, correção e evidência; abertos; achados da auditoria AUD-01..25 com classificação, estado e decisões pendentes |
| PARITY_MATRIX.md | Cada recurso do 2D e como foi verificado no HD-2D |
| MAP_COVERAGE.md | Os 11 mapas, biomas, estações e transições |
| ARCHITECTURE.md · DECISIONS.md · ART_DIRECTION.md | Desenho técnico e decisões |
| NEXT_TASKS.md | O que falta, por impacto |
| RELEASE_NOTES.md | O que muda para quem joga |
| `docs/learning/` | Curso de leitura do código em 17 capítulos (comece por `00-START-HERE.md`) |
| `docs/adr/` | As 8 decisões estruturais, com alternativas e quando reconsiderar |
| `tools/` | `verify-comment-only.mjs` (prova de mudança só em comentários) e `doc-coverage.mjs` (cobertura) |
| evidence/ | `desktop/` (tour), `journey/` (jornada), `performance/` (JSON + memória), `web/` (navegador) |
