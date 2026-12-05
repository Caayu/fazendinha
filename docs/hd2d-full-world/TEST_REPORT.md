# Relatório de testes

Máquina: Ryzen 7 5800X · RX 7700 XT · 32 GB · Windows 11 Pro 26300 · monitor 3840×2160 @ 120 Hz
com escala 200 %. Executáveis com `--width/--height` em pixels físicos (override de escala 1,0).

Legenda dos portões: **PASS** = verificado com evidência; **FAIL** = falhou; **BLOCKED** = não
pôde ser verificado (nunca conta como PASS).

## 1. Suítes automatizadas

| Suíte | Comando | Resultado |
|---|---|---|
| Núcleo (`fazendinha_wasm`) | `cargo test` na raiz | **24/24** |
| HD-2D (`crates/cozy_hd2d`) | `cargo test` | **27/27** |
| Lint HD-2D | `cargo clippy --all-targets` | **OK** (saída 0; 27 avisos de estilo anteriores, nenhum no código desta etapa) |
| WASM HD-2D | `cargo build --release --target wasm32-unknown-unknown` + `wasm-bindgen` | **OK** (4 min 10 s; `.wasm` 63,8 MB) |
| Jogo 2D sobre o núcleo alterado | `npm run build` + `npm test` | **7/7 suítes** (smoke, progressão, mina, saves, mapa, decoração, cozinha) |
| Jornada no executável real | `cargo run --release -- --journey` (1600×900) | **58/58 PASS** |
| Benchmarks desktop | `--benchmark` 1080p, 1440p (×2), 4K | ver PERFORMANCE.md |
| Imersão (vazamento) | `--benchmark --soak-seconds 600` e `300` com sondas | **Sem vazamento nas transições**; sem travar em 15 min de soak; OPEN-04 registrado (PERFORMANCE.md) |
| Navegador WebGPU real | ver seção 4 | **14/14 verificações** (Chromium 156 e Chrome 158, WebGPU); arrastar o dedo não verificado no navegador |

Testes do núcleo adicionados nesta etapa:
`care_tools_act_on_the_clicked_animal_not_the_nearest_one` (BUG-25) e
`a_crop_planted_by_clicks_grows_when_watered_and_is_harvested_by_a_click` (arar → plantar →
regar por cliques, dias passando, colheita por clique dá o item e XP).

Testes do HD-2D (27): cenas de todos os mapas em todas as estações; os 100 andares da mina
construídos, minerados até a escada e descidos a pé (com recompensas por bioma e limite no 100);
paletas e props de cada bioma; elevador (andar 1 e múltiplos de 5, exatamente os aceitos pelo
núcleo); chão andável plano; água; saves (3 slots, apagar/reabrir, backup, corrupção, importação,
exportação, índice legado, gravação de saída do navegador); arredondamento de tiles; telemetria.
Novos nesta etapa: toque dispara ao levantar; arrastar rola a coluna e não clica o botão onde
começou (com limites e escala da UI); toque sobrevive à reconstrução do painel; clique de mouse
copiado de um toque é ignorado; arquivo escolhido no seletor do navegador é importado pelo loop do
jogo num espaço livre; nome do save importado a partir do nome do arquivo.

## 1b. Upgrade de arte e animação (rodada mais recente)

| Suíte | Resultado |
|---|---|
| HD-2D `cargo test --release` | **34/34** (7 novos: rampas de cor, PNG, todos os clipes em todas as direções, impacto só depois de uma antecipação visível, braços acompanhando a ferramenta no golpe, todos os quadros dos animais, todas as culturas e obstáculos) |
| Núcleo `cargo test --release` na raiz | **24/24** |
| Jogo 2D `npm test` | **7/7 suítes** |
| Jornada 1600×900 | **58/58** na 3ª execução; 1ª: 57/58 (a janela ficou momentaneamente sem tamanho no passo 55, captura de 72 bytes); 2ª: 38/58 (uma galinha parada na frente do jogador fez o passo 14 “entrar no galinheiro” esgotar o tempo, e os passos que dependiam do ovo falharam em cascata) |
| Benchmark antes/depois | `evidence/visual-upgrade/bench_*.json`, VISUAL_UPGRADE §4 |

Antes de corrigir a jornada (D-26), ela dava 2/58 tanto na versão anterior quanto na nova: o
cursor real do Windows parado sobre a janela tinha prioridade sobre os toques simulados.

## 1c. Estabilização (rodada mais recente)

Base: `e4a1520`/`ba9f27c` (upgrade visual). Decisões D-27 a D-31 em DECISIONS.md.

| Suíte | Resultado |
|---|---|
| Núcleo `cargo test --release` (raiz) | **39/39** (24 na base): convivência em portas e passagens, incluindo as duas cenas de passagem em cadeia, que travam com o pedido de passagem desligado e passam com ele |
| HD-2D `cargo test --release` | **48/48** (34 na base): um clipe e uma cobrança por ação em todas as ferramentas, comandos rápidos, troca de ferramenta e de mapa no meio do golpe, pesca sem clipes alheios, carinho com o balde/tesoura na mão, obstáculos por estação, dependências da jornada |
| Jogo 2D sobre o núcleo alterado | `npm run build` + `npm test`: **7/7 suítes**; `web/fazendinha.wasm` reconstruído |
| Lint | `cargo clippy --all-targets`: HD-2D 27/29 avisos, os mesmos da base; nenhum aviso (raiz ou HD-2D) aponta para linha alterada nesta rodada |

**Jornada — 5 execuções seguidas por série, todas relatadas** (`evidence/stabilization/journey/`,
`run5.sh`, `summary.txt`, um `journey.json` por execução):

| Série | Binário | Resultado | Segundas tentativas | Ambiente |
|---|---|---|---|---|
| 1 | antes da passagem em cadeia | **5 × 58/58 PASS**, 0 FAIL, 0 CASCADE | 4 no total (execuções 2 e 4), cada uma com o motivo no passo: caminho replanejado após perda de foco ou 1,0 s bloqueado por animal; teclas pressionadas de novo após perda de foco | 5 perdas de foco; 0 quadros sem tamanho; 0 eventos do mouse real |
| 2 | final desta rodada | **5 × 58/58 PASS**, 0 FAIL, 0 CASCADE | **0** | nenhum evento |

Janela pedida e obtida 1600×900 em todas as 10. Antes da D-30 a jornada não separava falha raiz
de cascata; agora um passo que falha por causa de outro aparece como CASCADE com `caused_by`.

**Vídeos gravados pelo jogo real** (`--record`, 1280×720, 30 quadros/s, tempo do jogo avançando
exatamente 1/30 s por quadro; `evidence/stabilization/videos/`, um `*.events.csv` por vídeo com
teclas, posição, energia, água, clipe e quadro da animação e se o mundo está segurado pelo
impacto). Números do `summary.txt`:

| Vídeo | Entrada | Conferido |
|---|---|---|
| `01_enxada` | 4 × Espaço, virando para L, S, O, N | 4 golpes; energia 150 → 142 (2 por golpe); o tile arado aparece no quadro do impacto (quadro 4 do clipe, 0,21 s) |
| `02_regador` | idem | 4 golpes; energia −8; água 40 → 36 |
| `03_machado` | idem, 4 galhos | 4 golpes; madeira 24 → 32 |
| `04_picareta` | idem, 2 pedras e 2 minérios | 4 golpes; pedra 18 → 24, minério 6 → 10 |
| `05_foice` | idem, capim alto e mato | 4 golpes; energia −4; feno 0 → 4, sementes +1 |
| `06_pesca` | Espaço (lançar), Espaço na fisgada, Espaço segurado para subir a barra | 1 lançamento (energia −4 só nele), 1 peixe, só clipes de pesca |
| `07_colheita` | 3 × Espaço, virando para cada canteiro | 3 colheitas, 4 itens (um canteiro deu 2) |
| `08_ordenha` | 2 × Espaço | 1 ordenha (leite 3 → 4); o segundo aperto não anima nem dá leite |
| `09_carinho` | 2 × E com o balde na mão | 2 clipes de carinho (antes desta correção, o clipe era o da ordenha) |
| `10_porta_galinheiro_com_galinhas` | W até entrar, S até sair | entra e sai; 151 quadros |
| `11_porta_celeiro_com_vaca_e_ovelha` | idem | entra e sai em 200 quadros; **antes da passagem em cadeia este vídeo parava em 600 quadros com o jogador preso** |
| `12`–`15_estacao_*` | caminhada na estrada | as quatro estações no mesmo ponto |

Defeitos que esta rodada encontrou e corrigiu na causa: a vaca encaixotada por outros animais
parados na porta do celeiro (D-27, adendo) e o clipe da ordenha ao fazer carinho com o balde na
mão (D-28). Encontrado e **não** corrigido (regra de jogo, fora do escopo): culturas crescem em
qualquer estação no núcleo, então os canteiros continuam verdes no inverno (NEXT_TASKS #17).

**Versão web (WASM/WebGPU) — antes × depois** (`evidence/stabilization/web/`: `base_run1.json`,
`cur_run1.json`, `table.txt`). As duas versões foram compiladas aqui
(`cargo build --release --target wasm32-unknown-unknown` + `wasm-bindgen --target web`): a base
num worktree em `ba9f27c` (201 s) e a atual em `94a1cbf` + esta rodada (235 s). `.wasm` de
64,20 MB → 64,29 MB. Mesma máquina, Chrome 158, WebGPU (AMD rdna-3), DPR 2, `?bench=1`
(12 cenas, 1600×900 lógicos). Uma execução de cada.

| Medida | Base `ba9f27c` | Atual | Leitura |
|---|---|---|---|
| p50 em todas as 12 cenas | 8,3 ms | 8,3 ms | igual (120 FPS, limite da tela) |
| Pior p95 entre as cenas | 9,4 ms | 10,0 ms (`farm_rain`) | demais cenas ≤ 9,6 ms nas duas |
| Memória linear do WASM ao fim | 172,1 MB | 158,5 MB | −13,6 MB |
| Heap de JS | 25,0 MB | 26,1 MB | igual |
| Aquecimento de shaders | 8,57 s, 46 pipelines | 3,0 s, 46 pipelines | a atual rodou numa recarga, com o cache de shaders do Chrome já cheio; não compara |
| Carregamento até `ready` (recarga) | 5,1 s | 3,6 s | mesma ordem; o primeiro carregamento da base levou 12,1 s |
| Superfície | 3840×1890 | 3840×1778 | uma barra do Chrome tirou 56 px de altura na segunda execução |
| Erros de shader no console | nenhum | nenhum | só o aviso já conhecido de `wind_foliage.wesl` (import não resolvido) nas duas |
| Quadros > 50 ms dentro das cenas | 7 (quadros de ~1 s em `farm_day_walk`, `farmhouse`, `farm_zoomed_out`) | 17 (até 349 ms em `farm_rain`, até 534 ms em `town_day_walk`) e **um quadro de 46,9 s** na troca para `mountain` | ver abaixo |

**Picos: sem conclusão.** Os picos não se repetem entre as execuções nem caem nas mesmas
cenas. O pior da atual é um único quadro de 46,9 s, e o jogo seguiu a 120 FPS logo depois. Isso
bate com o Chrome parando de desenhar enquanto a janela dele está coberta por outra janela
(o computador estava em uso). O primeiro carregamento da versão atual **travou**: `ready` nunca
chegou, 40 quadros em 2 horas, sem erro no console. A recarga carregou normalmente em 3,6 s.
Não houve uma execução com o Chrome em primeiro plano e ninguém usando o computador. Por isso
esta rodada não separa a limitação da aba de travadas do jogo (OBS-02, NEXT_TASKS #4b). No
regime estável não há regressão medida.

**Sem medição (BLOCKED):**
- memória de vídeo (o WebGPU não expõe contador);
- GPU modesta (sem esse hardware aqui).

**Não refeito no navegador nesta rodada:**
- teste manual de teclado/mouse. A entrada **mudou** nesta etapa: os comandos passam pelo
  `ImpactGate` (f6dee26). O caminho é o mesmo no desktop e no navegador, e as 10 jornadas e os
  testes do animador o exercitam no desktop. Jogar no navegador está no roteiro de aprovação
  (HANDOFF).

## 2. Jornada no executável real

`cargo run --release -- --journey <dir> --width 1600 --height 900` abre o jogo normal (título, saves em
arquivos dentro de `<dir>/saves`) e joga como uma pessoa: **toques** (`TouchInput`) no centro
dos botões e em pontos do mundo projetados pela câmera, e **teclas** (`KeyboardInput`) para andar,
E, Esc, Espaço e digitar. Um botão só é tocado se estiver visível, habilitado e dentro do recorte
do painel. O cursor do sistema não é movido. Cada passo confere o efeito no jogo, na cena e em
disco. Relatório: `evidence/journey/journey.json` (com o relógio do jogo ao fim de cada passo);
captura de cada passo em `evidence/journey/`.

Atalhos declarados (não são entrada de jogador, aparecem na nota do passo):
* passo 42 teleporta dentro da Vila para perto da borda leste (a Vila já foi atravessada a pé
  nos passos 21–34);
* passo 52 reabre a pasta de saves e zera o `Game` antes de “Continuar” (prova que tudo vem do
  disco);
* passo 54 grava um arquivo `.faz` antigo em `saves/importar/` (é o que o jogador faria).

A jornada começa depois do pré-aquecimento de shaders (D-20), como o jogador: espera o painel
“Preparando os gráficos” sair. Desde esta etapa os toques disparam ao levantar o dedo (D-18), e o
passo `23b` arrasta o dedo de verdade (`TouchPhase::Moved` ao longo de 12 quadros).

**58/58 PASS** (executável release; registro em `evidence/journey/journey.json`). O binário desta
execução tinha duas linhas de log de diagnóstico a mais (abertura/fechamento do resumo da manhã,
para investigar o passo `47`), removidas depois; nenhuma muda o comportamento do jogo.

| Passo | Estado | Relógio do jogo | O que foi feito e conferido |
|---|---|---|---|
| `01_title_screen` | **PASS** | Primavera 1, 06:00 | Título aberto (Game::new() por trás, nada carregado); pasta de saves vazia |
| `02_tap_start_game` | **PASS** | Primavera 1, 06:00 | Toque em “Iniciar jogo” abriu os 3 espaços |
| `03_create_farm_typed_name` | **PASS** | Primavera 1, 06:08 | Nome digitado no teclado; “Criar e começar” criou “Jornada HD2D” no espaço 1 e gravou em disco |
| `04_hotbar_tap_does_not_reach_world` | **PASS** | Primavera 1, 06:14 | Toque no slot 1 da hotbar selecionou a enxada sem usar a ferramenta no mundo (energia 150, canteiros 4) |
| `05_till_plant_water_by_tapping_tiles` | **PASS** | Primavera 1, 06:38 | Tocando o tile (10, 9) na tela: arado, semeado (nabo) e regado; a retícula estava no mesmo tile; energia 150 → 146 |
| `06_walk_into_farmhouse` | **PASS** | Primavera 1, 06:43 | Andou até a porta (8, 6) e apertou W: entrou em Casa da Fazenda |
| `07_walk_out_of_farmhouse` | **PASS** | Primavera 1, 06:45 | Saiu a pé pela porta para Fazenda Vale Verde (8.5, 7.5) |
| `08_milk_cow_by_tapping_it` | **PASS** | Primavera 1, 07:34 | Ordenhadeira na mão; andou até a vaca Mimosa e a tocou na tela: leite 0 → 1 |
| `09_shear_and_hand_feed_sheep` | **PASS** | Primavera 1, 08:20 | Tesoura na mão: tocar a ovelha rendeu lã (0 → 1); feno levado da mochila à hotbar; tocar a ovelha a alimentou (feno 10 → 9, afeto 160 → 185) [mochila: tocou o item do espaço 12 e o espaço 10 da hotbar] |
| `10_collect_field_egg` | **PASS** | Primavera 1, 08:49 | Andou até o ovo no pasto e o tocou: ovos 0 → 1 [desviou de morador/animal no caminho em Fazenda Vale Verde (37.4, 10.4); esperou alguém sair do caminho em Fazenda Vale Verde (37.4, 10.4)] |
| `11_walk_into_barn` | **PASS** | Primavera 1, 08:59 | Andou até a porta (30, 5) e apertou W: entrou em Celeiro (Vacas & Ovelhas) |
| `12_fill_barn_trough_by_tapping` | **PASS** | Primavera 1, 09:12 | Andou até o cocho (8, 2) e o tocou: ração 6 → 9, feno 9 → 8 |
| `13_walk_out_of_barn` | **PASS** | Primavera 1, 09:20 | Saiu a pé pela porta para Fazenda Vale Verde (30.5, 6.6) |
| `14_walk_into_coop` | **PASS** | Primavera 1, 09:29 | Andou até a porta (36, 5) e apertou W: entrou em Galinheiro (Galinhas) |
| `15_collect_nest_egg` | **PASS** | Primavera 1, 09:44 | Andou até o ninho do galinheiro e o tocou: ovos 1 → 2 |
| `16_walk_out_of_coop` | **PASS** | Primavera 1, 09:53 | Saiu a pé pela porta para Fazenda Vale Verde (36.5, 6.6) |
| `17_fish_at_the_pond` | **PASS** | Primavera 1, 11:10 | Andou até a margem, tocou a água para arremessar, tocou de novo no '!' e segurou Espaço para recolher: peixes 0 → 1 (arremesso 1) |
| `18_atlas_blocks_world_then_sleep` | **PASS** | Primavera 2, 06:00 | Atlas bloqueou o toque no mundo; “Dormir agora” levou do dia 1 ao 2 e abriu o resumo da manhã |
| `19_morning_summary_and_autosave` | **PASS** | Primavera 2, 06:06 | Toque em “Levantar da cama” fechou o resumo; autosave da troca de dia gravou o dia 2 |
| `20_walk_out_of_farmhouse_morning` | **PASS** | Primavera 2, 06:17 | Saiu a pé pela porta para Fazenda Vale Verde (8.5, 7.5) |
| `21_walk_to_town` | **PASS** | Primavera 2, 07:07 | Atravessou a fazenda a pé até a borda leste: chegou à Vila em Vila Mineral (1.6, 15.8) |
| `22_walk_into_general_store` | **PASS** | Primavera 2, 07:36 | Andou até a porta (10, 8) e apertou W: entrou em Armazém do Jeff [desviou de morador/animal no caminho em Vila Mineral (9.6, 15.5)] |
| `23_counter_E_and_buy_by_tapping` | **PASS** | Primavera 2, 07:51 | E no balcão abriu a loja (que continua aberta); toque em “x1 (20g)” comprou: ouro 650 → 630, sementes 7 → 8; S pressionado não moveu o jogador |
| `23b_drag_shop_list_with_finger` | **PASS** | Primavera 2, 07:51 | Dedo sobre “x1 (20g)” arrastado 340 px para cima: a lista rolou e nada foi comprado (ouro 520 igual); toque em Some(BuyItem(19, 1)), antes fora da vista, comprou o item 19; arrasto para baixo começando nesse botão voltou ao topo (rolagem 0) sem comprar [lista rolada 0 → 225 pelo dedo] |
| `24_close_shop_by_tapping` | **PASS** | Primavera 2, 07:56 | Toque em “Fechar (Esc)” fechou a loja |
| `25_walk_out_of_general_store` | **PASS** | Primavera 2, 08:02 | Saiu a pé pela porta para Vila Mineral (10.5, 9.6) |
| `26_walk_into_ranch` | **PASS** | Primavera 2, 08:34 | Andou até a porta (10, 25) e apertou W: entrou em Rancho Yodel |
| `27_buy_chicken_at_ranch` | **PASS** | Primavera 2, 08:49 | E no balcão do Rancho; toque em “Adotar Galinha (450g)”: Pintadinha foi para a fazenda; ouro 520 → 70 |
| `28_walk_out_of_ranch` | **PASS** | Primavera 2, 08:56 | Saiu a pé pela porta para Vila Mineral (10.5, 26.6) |
| `29_walk_into_blacksmith` | **PASS** | Primavera 2, 09:58 | Andou até a porta (31, 8) e apertou W: entrou em Ferraria Saibara [desviou de morador/animal no caminho em Vila Mineral (26.4, 25.4)] |
| `30_walk_out_of_blacksmith` | **PASS** | Primavera 2, 10:00 | Saiu a pé pela porta para Vila Mineral (31.5, 9.6) |
| `31_walk_into_tavern` | **PASS** | Primavera 2, 10:47 | Andou até a porta (30, 25) e apertou W: entrou em Pousada & Taverna [desviou de morador/animal no caminho em Vila Mineral (26.6, 23.9)] |
| `32_walk_out_of_tavern` | **PASS** | Primavera 2, 10:48 | Saiu a pé pela porta para Vila Mineral (30.5, 26.6) |
| `33_talk_to_ann_by_tapping_her` | **PASS** | Primavera 2, 10:58 | Tocar a Ann abriu o diálogo com retrato; ela ensinou a receita de Omelete; Esc fechou o diálogo |
| `34_walk_west_edge_back_to_farm` | **PASS** | Primavera 2, 11:44 | Borda oeste da Vila levou à Fazenda em Fazenda Vale Verde (42.0, 15.8) |
| `35_new_chicken_is_drawn_on_the_farm` | **PASS** | Primavera 2, 11:51 | 4 animais em Fazenda Vale Verde, todos com sprite visível; a galinha nova (Pintadinha) está desenhada a 0.00 tile da posição da simulação |
| `36_walk_into_farmhouse_to_cook` | **PASS** | Primavera 2, 12:41 | Andou até a porta (8, 6) e apertou W: entrou em Casa da Fazenda |
| `37_cook_and_eat_omelet` | **PASS** | Primavera 2, 13:18 | Cozinha: “Preparar prato” fez a Omelete (2 ovos + leite); “Fechar”; omelete levada à mão; tocar o chão a comeu (energia 150 → 150, bônus Vigor ativo) [mochila: tocou o item do espaço 13 e o espaço 9 da hotbar] |
| `38_buy_decoration_and_change_roof` | **PASS** | Primavera 2, 13:34 | Decorar: comprou 5 Caminhos de Pedra (ouro 70 → 35); trocou o telhado para o estilo 1 |
| `39_walk_out_to_see_new_roof` | **PASS** | Primavera 2, 13:36 | Saiu a pé pela porta para Fazenda Vale Verde (8.5, 7.5) |
| `40_roof_rebuilt_and_path_placed` | **PASS** | Primavera 2, 13:54 | A cena da fazenda foi refeita com o novo telhado (variante 1); caminho de pedra trazido à hotbar pela mochila e posto tocando a grama em (7, 8) |
| `41_walk_to_town_again` | **PASS** | Primavera 2, 14:44 | Borda leste da Fazenda → Vila em Vila Mineral (1.6, 15.8) |
| `42_town_east_edge_to_mountain` | **PASS** | Primavera 2, 14:50 | Borda leste da Vila → Montanha em Montanha da Mina (1.6, 15.5) [teleporte para Vila Mineral (41.5, 15.5)] |
| `43_walk_into_cave` | **PASS** | Primavera 2, 15:24 | Andou pela trilha até a caverna: andar 1 (Mina do Vale (3.5, 4.4)) |
| `44_mine_rocks_until_mining_level_2` | **PASS** | Primavera 2, 16:54 | Picareta na hotbar; andou até 8 rochas e as tocou até quebrar: XP de mineração 0 → 54 (nível 2, +1 ponto) |
| `45_unlock_mining_skill_by_tapping` | **PASS** | Primavera 2, 17:09 | Habilidades → aba Mineração → “Olho de Garimpeiro” desbloqueado (pontos 1 → 0) |
| `46_elevator_back_to_mountain` | **PASS** | Primavera 2, 17:25 | Toque em “Voltar à Montanha da Mina” → Montanha da Mina (24.5, 12.5) |
| `46b_walk_mountain_west_edge_to_town` | **PASS** | Primavera 2, 17:56 | Trilha da Montanha até a borda oeste → Vila em Vila Mineral (46.0, 15.5) |
| `47_sleep_through_spring_to_summer` | **PASS** | Verao 1, 06:00 | 13 noites dormidas pelo atlas até o Verão (dia 1); climas vistos ao acordar: Breezy, Rainy, Sunny |
| `48_walk_out_into_summer` | **PASS** | Verao 1, 06:10 | Saiu a pé pela porta para Fazenda Vale Verde (8.5, 7.5) |
| `49_summer_scene_is_built` | **PASS** | Verao 1, 06:17 | A fazenda foi remontada com a paleta de Verão |
| `50_save_button` | **PASS** | Verao 1, 06:24 | Toque em “Salvar” gravou Fazenda Vale Verde, dia 1 do Verão, ouro 35, telhado e habilidade |
| `51_escape_pause_to_title` | **PASS** | Verao 1, 06:24 | Esc abriu a pausa; “Sair para o menu principal” salvou e voltou ao título |
| `52_continue_from_disk` | **PASS** | Verao 1, 06:33 | Toque em “Continuar” restaurou dia 1 do Verão, ouro 35, canteiros, 4 animais, caminho de pedra, receita e habilidade [SaveStore reaberto do disco e Game zerado antes de continuar] |
| `53_resize_window_and_keep_playing` | **PASS** | Verao 1, 07:16 | 1280×720 (UI 0,8×, mochila aberta por toque) → 1024×640 (UI 0,7×, retícula no tile tocado) → 1600×900 (UI 1,0×) |
| `54_import_old_2d_save_and_reform_house` | **PASS** | Primavera 5, 06:26 | Título → “Importar save (.faz)” leu o save antigo do 2D; “Jogar” abriu-o com ouro 777, dia 5 e casa, mina, receitas e habilidades nos valores iniciais; Decorar → “Reformar (300g)”: casa nível 1, ouro 477, fazenda remontada (variante 4) [save antigo (sem SKILLS/MINE/STRUCTS/HOUSE/COOK/DECOR) posto em saves/importar/] |
| `55_delete_asks_and_cancel_keeps` | **PASS** | Primavera 5, 06:26 | “Apagar save” pediu confirmação; “Cancelar” manteve o save em disco |
| `56_delete_confirmed` | **PASS** | Primavera 5, 06:26 | “Sim, apagar” removeu a fazenda do índice e do disco (confirmado reabrindo a pasta); a fazenda importada continuou intacta |

### Defeitos que a jornada encontrou nesta etapa

| Achado | Natureza | Desfecho |
|---|---|---|
| Fazenda apagada voltava ao reabrir (passo de exclusão) | Bug do jogo (BUG-20) | Corrigido no `persistence.rs` + teste |
| Tocar a ovelha com feno alimentava a vaca ao lado (`09`) | Bug do núcleo, também no 2D (BUG-25) | Corrigido no `Game::care_for_animal` + teste |
| Toque usava a posição do mouse se o cursor estivesse sobre a janela | Bug de entrada (BUG-26) | Corrigido (`update_hover`) |
| Karen parada na porta do Armazém bloqueava a entrada (`22`) | Comportamento original do núcleo (OBS-01) | A jornada recua como um jogador; registrado para decisão |
| Ann na Taverna à noite / animais abrigados após 18:30 (`33`, `35`) | Comportamento correto do jogo | A jornada procura a Ann e a galinha onde o jogo as pôs |
| “Fechar” + redimensionar no mesmo quadro (`53`) | Artefato do driver de teste | Separados em quadros diferentes |
| Passo de saída “passava” sem ter entrado (versão anterior do `30`) | Falso positivo do driver | Todo passo de travessia exige começar em outro mapa |
| Toque perdido quando o painel era reconstruído com o dedo na tela (`02` numa execução: “Iniciar jogo” não abriu os espaços, e todos os passos seguintes falharam) | Bug do jogo, trazido nesta etapa pelo toque ao levantar (BUG-29) | O dedo guarda a ação do botão, não o nó; teste `a_tap_survives_its_panel_being_rebuilt_while_the_finger_is_down` |
| Levantar um dedo e tocar com outro no mesmo quadro (`46`: “Mina G” caiu sob o painel de Habilidades que ainda fechava) | Artefato do driver (nenhum dedo levanta e toca em 0 ms) | A jornada espera um quadro entre levantar e tocar de novo |
| Botão de um painel recém-reconstruído fica invisível por um quadro (`09`, “Fechar”) | Artefato do driver: o nó só é posicionado no quadro seguinte, como para o olho do jogador | O toque espera até 30 quadros o botão aparecer |
| Toque no ovo caía numa galinha parada em cima dele (`10`) | Artefato do driver (o jogo dá prioridade ao animal, como no 2D) | A jornada espera o animal sair de cima do ovo |
| `47` falhou uma vez: o resumo da manhã já estava fechado 1 s depois de “Dormir agora” | **Causa não comprovada.** Execução anterior à correção do BUG-29; depois dela, 58/58 com registro de cada abertura e fechamento do resumo (todos pelo botão “Levantar da cama”) | Fica registrado; não se repetiu |

## 3. Portões

**25/25 PASS**, nenhum BLOCKED. A aprovação final continua sendo a validação manual.

Legenda da evidência: J = passo da jornada (§2), T = teste automatizado, C = captura do tour
(`evidence/desktop/`), W = verificação no navegador (§4).

| # | Portão | Estado | Evidência |
|---|---|---|---|
| 1 | Novo jogo | **PASS** | J `01`–`03` (título → “Iniciar jogo” → nome digitado → fazenda criada em disco); navegador W2 |
| 2 | Carregamento | **PASS** | J `52` (pasta reaberta, `Game` zerado, “Continuar” traz dia/ouro/mapa do disco), `54` (importar save antigo); T `create_save_load_delete_round_trip`, `corrupt_save_falls_back_to_backup_and_reports_errors`; navegador W8 (recarregar → Continuar) |
| 3 | Salvamento | **PASS** | J `19` (autosave na troca de dia), `50` (botão Salvar grava em disco), `51` (sair para o menu salva); T `file_backend_writes_atomically_with_backup`, `staged_exit_save_…`; navegador W5–W7 (botão, ocultar a aba, sair da página) |
| 4 | 11 mapas | **PASS** | J visita os 11 a pé (Fazenda, Casa, Celeiro, Galinheiro, Vila, Armazém, Rancho, Ferraria, Taverna, Montanha, Mina); T `every_map_builds_in_every_season`; C `evidence/desktop/` (51 capturas) |
| 5 | Conexões | **PASS** | J: 7 interiores entrando e saindo a pé; Fazenda ↔ Vila; Vila → Montanha; Montanha → Vila (`46b`); Montanha → Mina (caverna); Mina → Montanha (elevador); escadas da mina em T `every_floor_is_built_mined_and_descended_from_1_to_100` |
| 6 | Interiores | **PASS** | J `06`/`07`, `11`–`16`, `22`–`32`, `36`–`39`; C `19`–`26` |
| 7 | Movimentação/colisões | **PASS** | J anda por BFS sobre `Game::is_solid` com teclas reais (W/A/S/D); desvia de moradores/animais que bloqueiam (regra do núcleo); T `walkable_tiles_stay_flat_on_every_outdoor_map` |
| 8 | Seleção de tiles | **PASS** | J `05` (arar/plantar/regar tocando tiles projetados pela câmera), `40`, `53` (retícula conferida após redimensionar); BUG-07/09; T de arredondamento de tiles |
| 9 | Ferramentas/plantações | **PASS** | J `05`, `44` (picareta), `08`/`09` (ordenhadeira, tesoura, feno); núcleo `a_crop_planted_by_clicks_grows_when_watered_and_is_harvested_by_a_click` |
| 10 | Diálogos/lojas | **PASS** | J `23`/`24` (balcão com E, comprar tocando, fechar), `27` (Rancho), `33` (Ann, retrato); C `42`–`46` |
| 11 | Compra de animais + visual | **PASS** | J `27` (galinha comprada), `35` (a nova galinha é desenhada onde o jogo a pôs) |
| 12 | Alimentação/coleta | **PASS** | J `08` (leite), `09` (lã, feno na mão), `10`/`15` (ovos), `12` (cocho do celeiro) |
| 13 | Pesca | **PASS** | J `17` (lançar, segurar e soltar na lagoa; peixe no inventário) |
| 14 | Culinária | **PASS** | J `37` (cozinhar omelete pela UI, levar à hotbar, comer, buff Vigor) |
| 15 | Progressão/habilidades | **PASS** | J `44` (XP de mineração → nível 2), `45` (desbloquear habilidade tocando) |
| 16 | Decoração/reformas | **PASS** | J `38`–`40` (comprar decoração, trocar telhado, cena reconstruída, caminho colocado), `54` (reforma da casa: nível 1, ouro 777 → 477, cena muda) |
| 17 | Sono/calendário | **PASS** | J `18`/`19` (dormir pelo atlas, resumo da manhã), `47` (dormir até o Verão) |
| 18 | Clima/estação | **PASS** | J `47` (climas vistos ao acordar), `49` (cena do Verão); C estações/chuva |
| 19 | Mina | **PASS** | J `43`–`46`; T 100 andares construídos, minerados até a escada e descidos, recompensas por bioma, elevador (1 e múltiplos de 5), limite no 100; C 4 biomas |
| 20 | Transições sem vazamentos | **PASS** | Soak Vulkan 10 min: 24.246 transições, 2.213 andares novos, cache em 11, sem travar; soak com sondas: entidades, malhas, imagens e materiais constantes por 677 andares construídos (PERFORMANCE.md, “Soak”). Fica aberto o OPEN-04 (memória do processo sobe por quadro no Vulkan com FPS sem limite — não é das transições) |
| 21 | Inputs bloqueados pela UI | **PASS** | J `04` (toque na hotbar não chega ao mundo), `18` (atlas aberto bloqueia o mundo); BUG-04 |
| 22 | Saves antigos | **PASS** | J `54` (`.faz` antigo importado pelo título, abre e joga); T `legacy_profile_index_is_parsed`; navegador W9 (importar do 2D; originais idênticos) |
| 23 | Windows nativo | **PASS** | Jornada 58/58 no executável release; benchmarks release 1080p/1440p/4K |
| 24 | Navegador WebGPU real | **PASS** | Chromium 156 com WebGPU em hardware (RX 7700 XT): W1–W12 em §4 — novo jogo, clique no mundo, salvar, gravação ao ocultar e ao sair, Continuar, importar do 2D, redimensionar; 120 FPS a 1920×1080 |
| 25 | Redimensionamento/resoluções | **PASS** | J `53` (1280×720 → 1024×640 → 1600×900: UI 0,8× → 0,7× → 1,0×, mochila aberta por toque, retícula no tile tocado); benchmarks 1080p/1440p/4K; navegador W10 (640×400 → 1600×900 CSS, canvas até 3200×1800) |

## 4. Navegador

Navegador: **Chromium 156.0.8078.100** (painel de navegador do app Claude Desktop) com WebGPU em
hardware (AMD RDNA 3 / RX 7700 XT), DPR 2. Build `cargo build --release --target
wasm32-unknown-unknown` + `wasm-bindgen`, servido por `node serve-web.mjs 8097` — uma origem
nova, sem nenhum save real: o `localStorage` estava vazio antes do teste. Entrada: cliques e
teclas do navegador no canvas. A única exceção foi andar segurando `A`, feito com um
`KeyboardEvent` de DOM porque a ferramenta só pressiona e solta. Capturas em `evidence/web/`.

| # | Verificação | Resultado | Evidência |
|---|---|---|---|
| W1 | WebGPU disponível e jogo inicia | `navigator.gpu` + adaptador AMD RDNA 3; título renderizado | `01_title_webgpu.jpg` |
| W2 | Novo jogo por cliques e teclado | “Iniciar jogo” → espaço 1 → nome digitado (“sitio web”) → “Criar e começar”; save criado em `fazendinha_hd2d_v1:index` e `:save_<id>` | `02_slots_webgpu.jpg`, `03_new_farm_webgpu.jpg` |
| W3 | Clique no mundo | Clique num tile de grama ao lado do jogador: arado (canteiro `364:1` no save), energia 150 → 148 | `04_hoe_click_energy_148.png` |
| W4 | Andar | `A` segurado 0,9 s: o jogador andou ~2,5 tiles para a esquerda e a câmera seguiu | posição do jogador em `05_save_button_toast.jpg` |
| W5 | Salvar | Botão “Salvar” → toast “Fazenda salva.”; save com 10:26, energia 148 | `05_save_button_toast.jpg` |
| W6 | Gravação ao ocultar a aba (`visibilitychange`) | Ao ocultar o painel, o save passou de 626 para 752 minutos de jogo no mesmo instante, ~18 s de jogo que o autosave de 20 s ainda não tinha gravado | registro do gancho na página (`seenJustBefore` 626 → `afterPageFlush` 752) |
| W7 | Gravação ao sair da página (`pagehide`) | Navegar para outra página gravou 765 → 886 (14:46) | registro em `sessionStorage` (`__pagehideCheck`) |
| W8 | Carregar (recarregar → Continuar) | Título mostra “sitio web · salvo agora há pouco”; “Continuar” volta às 14:50, energia 148, mesma posição | `06_title_after_reload_continue.jpg`, `07_continued_14h50.jpg` |
| W9 | Importar save do jogo 2D | Perfil 2D de teste (cópia do save antigo da jornada) posto nas chaves do 2D desta origem nova; título oferece “Importar saves do jogo 2D (1)”; importado para o espaço 2; abre com dia 5, 777 g. **Chaves do 2D idênticas byte a byte antes e depois** (SHA-256) | `08_title_offers_2d_import.jpg`, `09_2d_import_done_originals_intact.jpg`, `10_imported_2d_farm_day5_777g.jpg` |
| W10 | Redimensionar | 960×540 → 640×400 → 1600×900 CSS: canvas 1920×1080 → 1280×800 → 3200×1800 físicos; UI reescala (barra de botões quebra em duas linhas a 640×400, sem cobrir a hotbar) | `11`–`13` |
| W11 | Desempenho 1080p | 120 FPS em todas as cenas (teto da tela), P99 ≤ 11,2 ms; 2,1 s de aquecimento no início | `web_bench_1080p.json`, PERFORMANCE.md |
| W12 | Console | Nenhum erro do jogo. Avisos: `powerPreference` ignorado no Windows (Chromium); import de `wind_foliage.wesl` resolvido tarde (as árvores e a grama com vento aparecem normalmente nas capturas); `Draw` com 0 índices na passagem de UI | `read_console_messages` |

**Verificações desta etapa** (OPEN-02/03/05), no **Chrome 158** do usuário via Claude in Chrome
(WebGPU, RX 7700 XT, janela 1920×945 CSS, DPR 2), na origem de teste `localhost:8097` com o
`localStorage` vazio antes; os dados de teste foram apagados no fim. O painel do app não serviu
para medir: com a janela do app fora da tela ele roda a ~1 quadro/s.

| # | Verificação | Resultado | Evidência |
|---|---|---|---|
| W13 | Importar `.faz` pelo seletor de arquivo | Clique real em “Importar save (.faz)” abriu o seletor (`<input type=file>`, `accept=.faz,.txt,text/plain`). **Simulado:** a escolha do arquivo — o `click()` do input foi interceptado para não abrir a janela do sistema, e um `File` (save antigo de teste da jornada) foi posto no input com `DataTransfer` + evento `change`. O jogo leu o arquivo, importou para o espaço 1 como “fazenda teste web” (nome do arquivo) e mostrou a mensagem; o input foi removido da página | `14_import_file_picker_chrome.jpg`; índice `fazendinha_hd2d_v1:index` com o perfil |
| W14 | Pré-aquecimento na carga | Painel “Preparando os gráficos: N de 28 cenas…” até `hd2d_ready()`; 7,8 s na primeira carga, 5,0 s numa recarga; A/B com `?warmup=0`: entrada no jogo 42,3 ms contra 2213,9 ms | `web_bench_warmup_ab_chrome.json`; PERFORMANCE.md, “Pré-aquecimento” |
| — | Rolar arrastando o dedo no navegador | **Não verificado no navegador.** O mesmo código (`TouchInput` do winit → `ui_pointer_system`) foi verificado no executável real (jornada `23b`) e em testes; no navegador não houve tela de toque nem foi injetado `PointerEvent` de toque | — |

Limites desta verificação: só Chromium (Chrome/Edge/Firefox não foram abertos); entrada pela
automação do navegador, não por mouse e teclado físicos; o painel do app não dispara
`visibilitychange` ao trocar de aba interna (o teste W6 usou o painel oculto, que dispara).
