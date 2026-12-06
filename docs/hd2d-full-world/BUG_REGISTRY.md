# Registro de bugs

Base auditada: `experiment/cozy-hd2d` @ `619b008` (glue em `src/simulation.rs` + `src/ui.rs`).
Estados: **Corrigido** (com evidência), **Aberto**, **Mitigado**.

| ID | Severidade | Sintoma | Causa raiz | Correção | Estado / evidência |
|---|---|---|---|---|---|
| BUG-01 | Crítica | Impossível sair da Fazenda: qualquer transição voltava para `MapId::Farm` | `simulation.rs` forçava `sim.game.map = MapId::Farm` a cada quadro (“manter a demo na fazenda”) e `rest_until_morning` também | Cena decidida por `SceneKey::of(&game)`; o glue não escreve mais em `game.map`; `simulation.rs` removido | Corrigido — tour de capturas visita os 11 mapas (`showcase::tests::capture_tour_covers_every_map_and_biome`) e o teste de transições do benchmark |
| BUG-02 | Crítica | Clicar na porta da casa fazia dormir em vez de entrar | Clique direito perto de `x 7..=9, y 6..=8` chamava `rest_until_morning`; dentro da Farmhouse, qualquer interação também dormia | Porta e cama tratadas pela simulação (`click_world`/`interact`); dormir pela cama, pelo atalho do mapa (“Dormir agora”) ou ao passar das 2h | Corrigido |
| BUG-03 | Crítica | Lojas, diálogos e cozinha fechavam sozinhos; resumo da manhã virava toast | O glue zerava `active_shop`, `active_dialogue_npc`, `kitchen_open` e convertia `morning_summary` em toast **todo quadro** | Overlay lê o estado de modal do `Game` e só reconstrói quando a assinatura muda; resumo da manhã é um modal com “Levantar da cama” | Corrigido — capturas `47_ui_morning`, `42..45_ui_shop_*`, `46_ui_dialogue`, `38_ui_kitchen` |
| BUG-04 | Alta | Clique na hotbar também usava a ferramenta no mundo | Não havia camada de UI: o mesmo clique ia para o botão e para o raio do mundo | `UiButton`/`UiBlocker` com camadas; `click_consumed`/`cursor_over_ui` bloqueiam o mundo; roda do mouse não troca slot com painel/modal aberto | Corrigido |
| BUG-05 | Alta | Personagem continuava andando/pescando após perder o foco (Alt+Tab, clique fora do canvas) | Teclas pressionadas permaneciam no `ButtonInput` | `WindowFocused(false)` zera `input_mask`, `reel_hold` e flags de pesca | Corrigido |
| BUG-06 | Alta | Atalhos de desenvolvedor (F5–F8, P, N) ativos para o jogador | Sem modo dev | `DevMode` (`--dev`/`?dev=1`); toasts marcados “[dev]” | Corrigido |
| BUG-07 | Alta | Clique fora do alcance agia no tile à frente do jogador | Fallback para `front_tile()` quando o cursor estava longe | Clique do mouse só age se `Game::click_target` aceitar o tile sob o cursor (ou houver personagem sob ele); retícula vermelha fora do alcance | Corrigido |
| BUG-08 | Alta | Câmera e picking presos às dimensões da Fazenda | `FARM_W/FARM_H` fixos em câmera, clamp do hover e buffers | `Game::map_dims(game.map)` em câmera, picking, splat e cenas | Corrigido |
| BUG-09 | Alta | Tile destacado ≠ tile afetado | Hover e ação calculados por caminhos diferentes (clamp e fallback) | `Hover` único alimenta a retícula e o clique | Corrigido |
| BUG-10 | Média | UI desproporcional em DPI alto / canvas | Tamanhos fixos em pixels físicos | `UiScale` pelo tamanho lógico da janela (0,62–2,2); `fit_canvas_to_parent`; override de escala só para captura/benchmark | Corrigido (desktop); web: ver TEST_REPORT |
| BUG-11 | Média | Executável abria direto na fazenda de demonstração | `create_showcase_game()` no início normal | Início no menu principal com `Game::new()`; demo só com `--showcase`/captura/benchmark | Corrigido |
| BUG-12 | Média | Relatório de desempenho anterior descartava quadros > 200 ms | Filtro no coletor (`dt < 250` no rAF; exclusões no benchmark) | `FrameTelemetry` sem exclusões; benchmark grava todos os quadros; rAF do `index.html` também | Corrigido |
| BUG-13 | Baixa | Grama alta e flores atravessando os arbustos de frutas (tile 19) | `push_meadow_tile` tratava o tile 19 (arbusto sólido) como canteiro de flores | Tile 19 recebe só uma franja baixa fora da copa; sem flores | Corrigido |
| BUG-14 | Baixa | Piso de pedra (tile 34) renderizado como grama no terreno | `build_splat_bytes` não mapeava o tile 34 | 34 → canal de pedra (255) | Corrigido |
| BUG-15 | Baixa | `rustc` estourava a pilha compilando `bevy_ui_render` com debuginfo no Windows | Limite de pilha padrão do rustc | `RUST_MIN_STACK` em `.cargo/config.toml` (sem mudar dependências) | Corrigido |
| BUG-16 | Baixa | Jogador sumia atrás de casas/árvores | Sem tratamento de oclusão | Oclusores translúcidos por grupo + silhueta do jogador (`XrayMaterial`) | Corrigido |
| BUG-17 | Baixa | Canteiro de flores bloqueava visualmente uma área andável; deck da varanda acima do chão | Geometria não seguia `is_solid`/`Y = 0` | Canteiro andável, deck rebaixado, teste `walkable_tiles_stay_flat_on_every_outdoor_map` | Corrigido |
| BUG-18 | Baixa | Tour de capturas podia sair antes de gravar a última imagem | `AppExit` no quadro seguinte ao último `Screenshot` | Espera de 1,5 s antes de sair | Corrigido |
| BUG-19 | Baixa | Emojis da simulação (♥, ★, ☀…) apareciam como quadrados | Fira Sans não tem esses glifos | `clean()` remove símbolos sem glifo; ícones gerados por código | Corrigido |
| BUG-20 | **Crítica** (integridade) | Fazenda apagada voltava ao reabrir o jogo quando era a última | `reload_index` caía no `index.bak` sempre que o índice não tinha perfis — um índice válido e vazio era “consertado” com o backup anterior à exclusão | `Index::parse_checked`: o backup só é usado se o índice principal faltar ou estiver ilegível | Corrigido — encontrado pela jornada (`56_delete_confirmed`); regressão em `file_backend_writes_atomically_with_backup` (apagar + reabrir; índice corrompido ainda recupera do backup) |
| BUG-21 | Média | Toast cobria a barra de botões; janelas de loja/painel sobrepunham a barra e a hotbar | Toast e modais posicionados sem reservar o espaço da barra de botões e da hotbar | Toast abaixo da barra (`top: 104px`); modais em jogo com margem de 100 px em cima e 96 px embaixo; janelas com `max_height: 100%`; barra de botões limitada a 72% da largura | Corrigido — capturas `42..45_ui_shop_*`, jornada `23_counter_E_and_buy_by_tapping` |
| BUG-22 | Média | Mina escura e azulada a ponto de esconder rochas e minérios | Iluminação da mina calibrada escura e fria demais | `LightingKind::Mine` com luz principal quente e ambiente neutro mais forte; a cor do bioma vem das luzes da paleta e das tochas | Corrigido — capturas `31..34_mine_*` |
| BUG-23 | **Alta** (integridade, paridade) | Navegador: fechar ou ocultar a aba podia perder até 20 s de jogo (o 2D grava em `pagehide`) | O loop do Bevy não roda com a aba oculta, então nenhum sistema consegue salvar nesse momento | O jogo deixa preparadas, a cada segundo, as gravações que `save_active` faria; a página chama `hd2d_flush_exit_save()` em `pagehide` e `visibilitychange` (oculta). Toda mudança nos saves descarta a cópia preparada | Corrigido — teste `staged_exit_save_keeps_the_latest_state_and_never_revives_a_deleted_farm`; validação no navegador em TEST_REPORT |
| BUG-24 | Baixa | `cargo clippy` falhava (lint `approx_constant` é erro) | `6.28` e `0.7071` literais | `TAU`/`FRAC_1_SQRT_2`; coordenada `6.28` reescrita | Corrigido |
| BUG-25 | **Alta** (jogabilidade; também no 2D) | Tocar/clicar a ovelha com feno alimentava a vaca ao lado (o mesmo valia para ordenhadeira e tesoura com outros animais por perto) | `click_world` achava o animal tocado mas chamava `use_active_item`, que escolhe o animal **mais próximo do jogador** (`find_nearby_animal(26)`) | `Game::care_for_animal(i)` aplica a ferramenta ao animal tocado (mesmo alcance de 26 px); `use_active_item` reutiliza a função | Corrigido — encontrado pela jornada (`09_shear_and_hand_feed_sheep`: “feno 10 → 9, afeto 160 → 160”); teste `care_tools_act_on_the_clicked_animal_not_the_nearest_one` |
| BUG-26 | Média | Em notebook com tela de toque, o toque agia onde estava o cursor do mouse | `update_hover` preferia `window.cursor_position()` ao toque | Dedo na tela vence; sem toque, vale o mouse | Corrigido |
| BUG-27 | Média (integridade da evidência) | A tabela de memória de PERFORMANCE.md dizia “bytes privados”, mas mostrava o conjunto de trabalho | `bench.ps1` (ferramenta de medição, fora do jogo) formatava números com a cultura do Windows (pt-BR, vírgula decimal) num CSV separado por vírgulas; o resumo lia as colunas erradas | CSV com cultura invariante (ponto decimal); CSVs antigos relidos e convertidos; tabela refeita com as duas medidas | Corrigido — encontrado ao analisar o soak |
| BUG-28 | Média (usabilidade, toque) | Em telas de toque, listas e painéis maiores que a janela não rolavam com o dedo; arrastar a partir de um botão o acionava (OPEN-03) | O toque disparava o botão ao encostar, como o mouse, e só a roda do mouse rolava as colunas `UiScroll` | `TouchGesture`: o toque dispara ao levantar o dedo sem ter arrastado (> 10 px); arrastando, a coluna sob o dedo acompanha (`drag_scroll_offset`) e nada é acionado; cliques de mouse copiados do toque são ignorados por 0,5 s (D-18) | Corrigido — testes `a_tap_fires_when_the_finger_lifts`, `a_drag_scrolls_the_column_…`, `the_mouse_clicks_on_press_but_…`; jornada `23b_drag_shop_list_with_finger` (lista rolada pelo dedo sem comprar; item antes fora da vista comprado por toque; arrastar de volta ao topo) |
| BUG-29 | **Alta** (introduzido e corrigido nesta etapa) | Um toque podia não fazer nada se o painel fosse reconstruído enquanto o dedo estava na tela (na jornada: “Iniciar jogo” logo após o carregamento) | Com o toque ao levantar (BUG-28), o dedo guardava o nó do botão; a reconstrução do painel (texto ou estado mudou) apagava o nó antes de o dedo levantar | O dedo guarda a **ação** do botão e dispara se um botão habilitado com a mesma ação ainda existir (mesmo que o nó novo só fique visível no quadro seguinte) | Corrigido — encontrado pela jornada; teste `a_tap_survives_its_panel_being_rebuilt_while_the_finger_is_down`; jornada 58/58 depois |
| BUG-30 | Baixa (usabilidade) | Importar `.faz` no navegador pedia para colar o texto do save numa caixa `prompt()` (OPEN-02) | Não havia seletor de arquivo na versão web | `browser_pick_save_file`: seletor do sistema (`<input type=file>`), leitura com `FileReader`, importação no loop do jogo pela mesma rotina do desktop (D-19) | Corrigido — teste `a_picked_file_is_imported_into_a_free_slot_by_the_game_loop`; navegador W13 (TEST_REPORT §4) |
| BUG-31 | Média (desempenho) | Navegador: o primeiro quadro do jogo levava até 2,1 s (4 quadros > 50 ms) compilando pipelines WebGPU; desktop: 168–218 ms no início e 62 ms na primeira noite (OPEN-05) | Pipelines compiladas só quando algo é desenhado com elas pela primeira vez | Pré-aquecimento atrás do painel “Preparando os gráficos”: 28 visuais numa fazenda descartável até o `PipelineCache` não ter nada compilando (D-20) | Corrigido — desktop 1440p: 0 quadros > 50 ms depois do painel (antes: 3, pior 125,7 ms); Chrome: entrada no jogo com pior quadro 42,3 ms (antes 2213,9 ms, 6 quadros > 50 ms); PERFORMANCE.md, “Pré-aquecimento” |

## Abertos / limitações conhecidas

| ID | Descrição | Impacto | Próximo passo |
|---|---|---|---|
| OPEN-01 | ~~Navegador: não há gravação ao fechar a aba~~ | — | Resolvido como BUG-23 (resta no máximo 1 s de jogo não preparado) |
| OPEN-02 | ~~Importar `.faz` no navegador usa `prompt()`~~ | — | Resolvido como BUG-30 |
| OBS-01 | Moradores param e olham para o jogador quando ele está a menos de 30 px (`world.rs`, comportamento original do núcleo, igual no 2D). Karen faz uma parada na frente da porta do Armazém (10,10): se o jogador esperar colado nela, ninguém se move | Pequeno incômodo; basta dar um passo para trás | Avaliar com o usuário se a parada educada deve ignorar quem está numa porta (mudaria o 2D também) |
| OPEN-03 | ~~Rolagem de painéis por arrastar o dedo~~ | — | Resolvido como BUG-28 |
| OPEN-04 | Desktop, backend Vulkan (padrão do wgpu nesta RX 7700 XT), FPS sem limite: a memória do processo sobe em degraus ao longo da sessão — no soak de 10 min, conjunto de trabalho 366 → 380 MB e bytes privados 891 → 914 MB, degraus quando o número de quadros passa por 2¹⁴…2¹⁸ | Lento (~1,4 MB/min a ~485 FPS); com vsync (o padrão do jogo) ficou estável nos 3 últimos minutos de 10; no DX12 estabiliza | As sondas do soak mostram entidades, malhas, imagens e materiais constantes por 677 andares construídos: não é vazamento do jogo nem das transições. Investigar o caminho Vulkan do wgpu/driver (NEXT_TASKS #9). Ver PERFORMANCE.md, “Soak” |
| OPEN-05 | ~~Navegador: primeiro quadro do jogo leva até 2,1 s compilando pipelines~~ | — | Resolvido como BUG-31. Custo registrado: o painel de carregamento fica 7,8 s no navegador (5,0 s com cache) e 1,2–2,0 s no desktop |
| OBS-02 | Navegador (Chrome 158): quadros isolados de ~1 s (1001–1008 ms) em cenas diferentes a cada execução, com e sem pré-aquecimento | Se forem do jogo, seriam travadas visíveis; o valor quase constante sugere a aba limitada a 1 quadro/s pelo navegador (janela sem foco/coberta durante a automação) | Medir com a janela em primeiro plano e sem automação (o usuário, no roteiro de validação); não descontado das contagens |

## Achados da auditoria educacional (AUD-01 a AUD-25)

Encontrados ao documentar o código inteiro (dezembro de 2026). A rodada de correções seguinte
(commits `b223e4d` a `4d18b26`) classificou todos e corrigiu os que tinham correção objetiva; os
que dependem de uma regra de jogo estão em "Decisões pendentes", com alternativas.

### Classificação e estado

Severidade: **Crítica** (trava ou perde progresso), **Alta** (perde itens ou quebra uma regra
central), **Média** (comportamento errado visível), **Baixa** (texto, visual menor, ferramenta).
"Risco de dados" = chance de o jogador perder progresso ou itens. "Risco de roteiro" = quanto o
problema atrapalharia os próximos sistemas (Living Agriculture, Production Chains, Animal Life...).

| ID | Sev. | Impacto no jogador | Causa raiz confirmada | Risco de dados | Risco de roteiro | Complexidade | Depende de | Estado |
|---|---|---|---|---|---|---|---|---|
| AUD-01 | Crítica | HD-2D fecha ao **listar** os saves; 2D carrega estado impossível | Leitura permissiva (`unwrap_or`) e fatia `&piece[..2]` de um texto UTF-8 por bytes | Alta (o jogador pode apagar o espaço achando-o perdido) | Alta: todo sistema novo persiste estado | Média | — | **Corrigido** `b223e4d`: leitores estritos por seção, `SaveError::Corrupt`, `.corrupt` preservado, espaço danificado visível |
| AUD-02 | Alta | Pânico ao abrir um baú num andar < 10 (save editado) | `CHEST` aceito em qualquer andar na importação; `floor / 10 - 1` estoura | Média | Baixa | Baixa | AUD-01 | **Corrigido** `b223e4d` (leitura recusa; `mine_interact_tile` com `checked_sub`) |
| AUD-03 | Alta | Itens somem com a mochila cheia (obstáculos, peixe, ovos, colheita, baús) | Retorno `false` de `add_item` ignorado; operações não atômicas (tira antes de dar) | Alta | Alta: Production Chains e Mastery movem itens o tempo todo | Média | — | **Corrigido** `3744b93`: `add_items` tudo-ou-nada, `can_add`, aviso único; ações não acontecem sem espaço |
| AUD-04 | Média | Ovos nos ninhos somem ao recarregar; nível de ferramenta 0; estrutura no pasto | Formato sem seção para os ninhos; leitura sem domínio | Média | Média: Living Economy precisará de `total_earned` | Baixa | ADR 0006 | **Parcial** `3744b93`/`b223e4d`: seção `EGGS`, `TOOLS` 1..=5, estrutura no pasto volta à mochila. `rng`, `total_earned` e `last_shipped_gold` esperam decisão (D-4) |
| AUD-05 | Média | Importação falha deixa índice divergente; download pode falhar; `<input>` sobrando | Rollback só em memória; revogação imediata do Blob; leitor JSON sem strings | Baixa | Baixa | Baixa | — | **Corrigido** `9a30712` |
| AUD-06 | Baixa | Servidor local cai com URL malformada; build "passa" com cargo falhando | `URIError` sem `try`; prefixo de texto; `$LASTEXITCODE` ignorado | — | — | Baixa | — | **Corrigido** `9a30712` |
| AUD-07 | Alta | Cocho com ração nunca esvazia: alimentar é de graça | Desde o primeiro commit 2D (`c53ea26`): a manhã faz `fed_today = trough > 0` sem descontar | — | Alta: Animal Life parte da alimentação | Baixa | — | **Corrigido** `3744b93` com a regra do texto do jogo (uma porção por animal por dia). Ritmo e generosidade: decisão D-1 |
| AUD-08 | Média | Buquê ao cônjuge rebaixa o casamento para namoro | Buquê não olhava `Married` | Média (estado inconsistente salvo) | Média: Living Village | Baixa | — | **Corrigido** `4259e93`; o save repara cônjuges já gravados como namoro |
| AUD-09 | Baixa | Ração na mão dá +25 de afeição sem limite diário | Sem contador diário | — | Média: Animal Life | Baixa | Regra | **Decisão D-2** |
| AUD-10 | Baixa | Regar o regado gasta água | Carga descontada antes de conferir o canteiro | — | Baixa | Baixa | — | **Corrigido** `3744b93` |
| AUD-11 | Baixa | `E` age num anel sem dica de contexto | Raios diferentes em dica e ação | — | Baixa | Baixa | — | **Corrigido** `4259e93` (`NPC_REACH_PX`, `ANIMAL_CARE_REACH`) |
| AUD-12 | Média | Clicar num animal faz carinho no mais próximo | Clique chamava `interact()` | — | Média: Animal Life | Baixa | — | **Corrigido** `4259e93` (carinho no clicado, ou aviso de distância) |
| AUD-13 | Baixa | Animais recolhem às 19:00, o texto diz 18:30 | `sync_animal_locations` só na virada de hora | — | Baixa | Baixa | Regra | **Decisão D-3** |
| AUD-14 | Baixa | Textos errados (habitats, "3x2", rochas, toast repetido, Jeff romanceável) | Textos desatualizados | — | — | Baixa | — | **Corrigido** `4259e93` |
| AUD-15 | Média | Telas mostram preços/limites que podem divergir da regra | Tabelas copiadas nos frontends | — | Alta: Living Economy muda preços | Média | API WASM | **Parcial** `4259e93`/`4d18b26`: o HD-2D lê do núcleo (rótulos de nível, preços do rancho, capacidade, reforma, bônus da refeição). `web/app.js` mantém cópias comentadas (sem ponte WASM para tabelas) |
| AUD-16 | Alta | No 2D, a caminhada congela após ~28 s andando (aldeões ~39 s) | `walk_anim as u8` satura em 255 (255/9 ≈ 28,3 s); fases dos animais e aldeões também sem limite | — | Baixa | Baixa | — | **Corrigido** `486adb8` (`advance_phase` dá a volta; teste de 60 s sem gráficos) |
| AUD-17 | Média | Copas cobrem a cabeça de quem está ao sul; saltos de luz | Sem ordenação por profundidade | — | Média: Farm Builder põe objetos altos | Alta | Validação visual | **Pendente**; `render_entities` agora isola a etapa a trocar |
| AUD-18 | Baixa | Vigas mostram faces internas | Ordem de cantos de `push_beam` | — | Baixa | Baixa | Validação visual | **Pendente** |
| AUD-19 | Baixa | Sombra das copas parada | `prepass_vertex_shader` não trocado | — | Baixa | Baixa | Validação visual | **Pendente** |
| AUD-20 | Baixa | Vento/água saltam a cada hora | `globals.time` dá a volta em 3600 s | — | Baixa | Média | Regra de shader | **Decisão D-6** |
| AUD-21 | Baixa | Ovelha/galinha virada à direita com corpo não espelhado | Espelhamento parcial do sprite | — | Baixa | Baixa | Validação visual | **Pendente** |
| AUD-22 | Baixa | Ícones e efeitos de UI levemente tortos | Sinais trocados | — | Baixa | Baixa | Validação visual | **Pendente** |
| AUD-23 | Baixa | Retrato com humor diferente em dois painéis; rolagem atravessa camadas | Limiares duplicados; rolagem sem camada | — | Baixa | Baixa/Média | — | **Parcial** `2635f09`: `PORTRAIT_LOVE_HEARTS` único. Rolagem por camada e "salvo há N min" pendentes |
| AUD-24 | Média | Trocar de fazenda com save inválido seguia com jogo novo (risco de sobrescrever o save); toast some; teclas repetem | Retorno de `loadFromBrowser` ignorado; `syncHud` apagava o toast do JS | Alta (sobrescrita pelo salvamento automático) | Baixa | Baixa | — | **Corrigido** `2635f09`. "Atalhos cancelam a pesca": decisão D-7; o modo "profiles" continua sem entrada no menu |
| AUD-25 | Baixa | Faces invisíveis, degraus da mina na mesma altura, props diferentes do resto do jogo | Ordem de vértices, `* 0.0` | — | Baixa | Média | Validação visual | **Pendente** (mudança visual: conferir jogando) |

### Decisões pendentes (pedem aprovação)

| # | Assunto | Comportamento atual (depois das correções) | Alternativas |
|---|---|---|---|
| D-1 | Ritmo do cocho (AUD-07) | A manhã serve uma porção a cada animal; abastecer alimenta na hora quem está com fome; à noite, quem não comeu come se houver | (a) manter; (b) consumir só à noite, e dar ração na mão poupa o cocho; (c) abastecer alimenta todos e conta como o dia (mais generoso, perto do original). Com (a), 1 feno (3 porções) dura 1 dia para 3 animais: o feno a 20g pesa mais na economia do que antes |
| D-2 | Ração na mão (AUD-09) | +25 de afeição por ração, sem limite | 1 por animal por dia (como o carinho), ou rendimento decrescente |
| D-3 | Horário de recolher (AUD-13) | Age às 19:00 | Rodar `sync_animal_locations` ao mudar de faixa horária, ou ajustar o texto para 19:00 |
| D-4 | `rng`, `total_earned`, `last_shipped_gold` no save (AUD-04) | Não salvos: a sequência aleatória recomeça igual ao recarregar | Seção nova (`STATS|...`); `rng` salvo muda a reprodutibilidade de testes por save |
| D-5 | Mochila cheia nas recompensas automáticas | Ovos da manhã que não cabem são contados e avisados no resumo; o omelete do cônjuge não vem se não couber (o texto diz isso); a semente bônus da capina não é dada | Deixar no chão/ninho para depois; caixa de "achados" na casa |
| D-6 | Relógio dos shaders (AUD-20) | Salto a cada hora de sessão | Tempo próprio com período múltiplo dos ciclos dos shaders |
| D-7 | Atalhos durante a pesca (AUD-24) | Abrir uma janela cancela a pesca | Bloquear atalhos enquanto pesca, ou manter |
| D-8 | Namorar outra pessoa sendo casado; buquê para quem já namora | Permitido / recusa sem consumir | Bloquear namoro paralelo |
| D-9 | Culturas no inverno (NEXT_TASKS #17) | Ver NEXT_TASKS | — |

### Riscos residuais conhecidos

* Carregar um save antigo com estrutura ou decoração sem lugar e a mochila cheia ainda pode perder
  esse item (caminho raro de compatibilidade; o save novo nunca gera essa situação).
* O HD-2D usa `f32` para o tempo decorrido do Bevy: em sessões de vários dias seguidos a precisão
  das animações cai (o 2D usa contadores que dão a volta e não tem esse problema).
* `web/fazendinha.wasm` é versionado e publicado como está pelo `pages.yml`: toda mudança futura do
  núcleo pede `npm run build` e um commit do binário novo, senão o 2D publicado fica para trás.

### Descrição original dos achados

Linhas aproximadas, na versão documentada antes das correções. "Confirmado" = conferido lendo o
código; os demais vinham da leitura de quem documentou o arquivo.

### Integridade e travamentos

| ID | Onde | Achado | Próximo passo |
|---|---|---|---|
| AUD-01 | `src/save.rs`, linha `MINE` (~424) | **Confirmado.** Um pedaço de 3 bytes UTF-8 válido com caractere multibyte (ex.: `aé`) faz `&piece[..2]` cortar no meio do caractere e entrar em pânico. `validate_save` não olha essa linha, e o HD-2D faz `from_save` de todos os espaços ao listar os saves (`persistence.rs` ~390), então um save corrompido pode derrubar a tela de título | Validar `piece.is_char_boundary(2)` (ou trabalhar em bytes); teste com save malformado |
| AUD-02 | `src/mine.rs`, `mine_interact_tile` (~369) | `self.mine_floor / 10 - 1` estoura com um `CHEST` num andar abaixo de 10. A geração nunca faz isso, mas a importação de save aceita o tile em qualquer andar | Ignorar baús fora dos andares múltiplos de 10 na importação |
| AUD-03 | `farming.rs`, `fishing.rs`, `calendar.rs`, `livestock.rs` | **Confirmado.** Vários `add_item` ignoram o retorno `false` (mochila cheia): obstáculos somem sem dar o item, o peixe conta como capturado, o ovo do amanhecer e o omelete do cônjuge se perdem (mas entram no resumo), ordenhar/tosquiar não faz nada e não avisa | Decidir a regra (largar no chão, avisar ou não executar) e aplicar em todos os pontos |
| AUD-04 | `src/save.rs` | Não vão para o save: `coop_eggs` (ovos nos ninhos somem ao recarregar), `rng`, `total_earned`, `last_shipped_gold`. `TOOLS` não é limitado a 1..=5 (nível 0 dá custo de melhoria 0). `parts.is_empty()` nunca é verdadeiro, então `STRUCTS` importado não barra o pasto que `place_structure` proíbe | Ampliar o formato com versão (ADR 0006) |
| AUD-05 | `crates/cozy_hd2d/src/persistence.rs` | Caminho de erro de `import_text` deixa o índice em disco diferente do da memória; `parse_legacy_profiles` aceita id vazio ou longo e não trata `}` dentro de string nem `\b \f \r` e pares substitutos; `browser_download` revoga a URL do Blob logo após o clique (alguns navegadores podem não baixar); `browser_pick_save_file` pode deixar o `<input>` na página | Testes por caso; conferir o download nos navegadores |
| AUD-06 | `crates/cozy_hd2d/serve-web.mjs` (~44/50), `build-web.ps1` (~38) | Percent-encoding malformado derruba o servidor de desenvolvimento (`URIError`); a checagem de pasta aceita irmãs que comecem com `web`; o build web não confere `$LASTEXITCODE` do cargo | Ferramentas de desenvolvimento: corrigir junto com NEXT_TASKS #10 |

### Regras de jogo que divergem do texto ou da intenção aparente

| ID | Onde | Achado | Próximo passo |
|---|---|---|---|
| AUD-07 | `src/world/calendar.rs` (~125–129) | **Confirmado.** O cocho nunca esvazia enquanto tem ração: `fed_today` amanhece `true` sempre que sobra ração, e só animais com `fed_today == false` descontam porção | Decidir o consumo diário pretendido |
| AUD-08 | `src/world/villagers.rs` (~372) | Dar o Buquê ao cônjuge (10 corações) rebaixa `Married` para `Dating`, com `married_to` ainda `Some` | Ignorar o Buquê para quem já é casado |
| AUD-09 | `src/world/livestock.rs` (~469) | Ração na mão não tem limite diário (+25 de afeição a cada uma); o carinho é 1 vez por dia | Decidir o limite |
| AUD-10 | `src/world/farming.rs` | Regar um canteiro já regado gasta carga do regador | Decidir se deve gastar |
| AUD-11 | `src/world/actions.rs` | Raios da dica de contexto (28/24 px) menores que os de `interact` (30/26 px): há um anel em que `E` age sem dica. O braço do fogão em `update_context_hint` é inalcançável | Usar as mesmas constantes |
| AUD-12 | `src/commands.rs` | Clicar num animal sem ferramenta de cuidado chama `interact()`, que age no animal **mais próximo**, não no clicado (o mesmo tipo de erro do BUG-25) | Passar o índice clicado |
| AUD-13 | `src/world/livestock.rs` (~55) | O limite de 18:30 para recolher os animais só age às 19:00 (`sync_animal_locations` roda na virada de hora) | Rodar na mudança de faixa ou ajustar o texto |
| AUD-14 | Textos | Tucunaré "dias Ensolarados" e Rei Dourado: o sorteio ignora o clima; "Prata (Área 3x2)" cobre 7 tiles; "Quebre X/Y rochas" mostra *restantes*; o toast "Andar X descoberto" repete a cada entrada; `npcs.rs:208` escreve `romanceable: true == false` | Ajustar textos ou regras |
| AUD-15 | Tabelas duplicadas | Preços, capacidade (14), custos da casa (300/800), "+60 min" e índices de aba aparecem fixos em `ui/screens.rs` e em `web/app.js` (CROPS, custos de ferramenta, `decor_offer`, `xp_for_level`) | Ler do núcleo (funções `item_buy_price`, `ANIMAL_CAPACITY`…) |

### Visual e animação (conferir jogando)

| ID | Onde | Achado |
|---|---|---|
| AUD-16 | `src/world/tick.rs` (~125) + `src/render/frame.rs` (~275/300) | **Confirmado no código.** `walk_anim` cresce sem limite e `as u8` satura em 255: no jogo 2D a caminhada congela no quadro 3 depois de ~28 s andando sem parar (~39 s para aldeões) |
| AUD-17 | `src/render/frame.rs` | Sem ordenação por profundidade: árvores são pintadas depois das entidades (a copa cobre a cabeça de quem está logo ao sul); copas da coluna à esquerda da tela somem; a tinta da noite salta às 19:00; o golpe assume 0,32 s e o gado usa 0,22 s; `FLOWERBED` nos interiores é canteiro no 2D e vaso no HD-2D |
| AUD-18 | `crates/cozy_hd2d/src/meshes.rs`, `push_beam` (~200) | Ordem dos cantos dá normais para dentro nas 6 faces: com culling padrão, as vigas mostram as faces internas do lado oposto |
| AUD-19 | `materials.rs` (`WindExtension`) | Só o `vertex_shader` é trocado, não o `prepass_vertex_shader`: a sombra das copas fica parada enquanto a copa balança |
| AUD-20 | Shaders | `globals.time` volta a 0 a cada 3600 s (`elapsed_secs_wrapped`): vento, água e nuvens dão um salto por hora. `terrain.wesl`: degrau de cor a 0,2 tile da borda do mapa |
| AUD-21 | `pixelart/creatures.rs` | Corpo central de ovelha (~4 px) e galinha (~2 px) não espelhado quando viradas para a direita; o sombreamento da vaca espelha junto |
| AUD-22 | `ui/mod.rs`, `actors.rs`, `hud.rs` | Estrela da UI provavelmente de cabeça para baixo; risco de chuva inclinado ao contrário da deriva; pulso da retícula deriva para sudeste; ícone do peixe passa 4% do topo da trilha |
| AUD-23 | `ui/mod.rs`, `ui/screens.rs` | A rolagem ignora camadas (rolar sobre o prompt rola a janela de trás); "salvo há N min" fica velho (fora da assinatura); retrato feliz com ≥ 5 corações num painel e ≥ 6 no outro |
| AUD-24 | `web/app.js` | O toast de "Salvar" some no quadro seguinte; KeyR/KeyM repetem com a tecla segurada; atalhos cancelam a pesca; a roda do mouse não é bloqueada por cozinha/diálogo/manhã; o modo "profiles" nunca abre e o retorno de `loadFromBrowser()` é ignorado |
| AUD-25 | `crates/cozy_hd2d/src/scene/` | Faces com ordem de vértices ao contrário da normal (provavelmente descartadas pelo culling): fita de água da cascata da montanha (`push_cascade`), topo e corte das paredes e fiapos de palha dos interiores, parede interna da bacia da fonte. O lampião e um caixote da montanha ficam dentro de tiles de falésia; os 3 degraus da escada da mina ficam na mesma altura (`- i as f32 * 0.0`); na fazenda, `BENCH`, `HAY_BALE` e `LOG_PILE` viram placa, cilindro e pedregulho, enquanto a vila e os interiores usam `push_bench`, `push_log_pile` e `push_hay_bale`; árvores da borda não desenhadas ainda têm oclusor |

### Higiene de código (sem efeito no jogo)

Campos escritos e nunca lidos (`sun_warmth` e `map_uv` do terreno, `fish_cast_until`,
`frames_rendered`, `Particle::max_life`, `home_x/home_y` e `anim_phase` dos aldeões,
`DynamicSync::rebuilds`, `last_shipped_gold`, `total_earned`); código redundante (`.min(0.1)` em
`step_simulation`, que o `tick` já limita a 0,05 s; `sync_animal_locations` chamado duas vezes;
`DynamicSync` iniciado duas vezes; braço `_ => (35, 1)` inalcançável em `npcs.rs`); o ângulo da
câmera (`PITCH_DEG`) repetido como 40°/34° em `meshes.rs`; `sync_critters` marca 14 entidades como
alteradas a cada quadro; `sync_player` pede `ResMut` sem usar; `wasm_api.rs` sem
`cfg(target_arch = "wasm32")`; `json_escape` não escapa controles além de `\n`/`\r`; `TILE = 16`
pouco usado (`16.0` e `>> 4` fixos); duas funções `darker` com fatores diferentes; cinco funções de
`hd2d_sprites.rs` sem chamador fora do arquivo.

### Ferramentas de teste e evidência (sem efeito no jogo)

`showcase.rs`: `needs_animals = animals.len() < 4` é sempre verdadeiro (`Game::new` já cria 3), então a
vitrine termina com 6 animais e nomes repetidos. `recorder.rs`: `park` clona animais (nomes e afeição
repetidos) e o clipe `07_colheita` colhe com sementes na mão. `journey.rs`: na etapa 17 a pausa de
0,6 s antes de relançar a linha não acontece no caminho 2 → 1 (`stage_t` não é zerado); a nota de
espera da etapa 10 se perde se já houver outra; a etapa 52 fixa `animals.len() == 4`; campos de
`Memory` são reaproveitados com outros significados.
