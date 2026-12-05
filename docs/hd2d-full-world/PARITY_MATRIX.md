# Matriz de paridade 2D → HD-2D

Referência 2D: `web/app.js` + `web/save-store.js` (mesma simulação via WASM).
Coluna **Verificação**: T = teste automatizado, C = captura do tour (`evidence/desktop/`),
J = passo da jornada no executável real (`evidence/journey/`, toques e teclas injetados na entrada
do Bevy, passando pela UI), B = benchmark/estresse, M = jogo manual (pendente da validação do
usuário). “—” = sem verificação automática; fica para a validação manual.

## Fluxo de jogo e saves

| Recurso 2D | HD-2D | Verificação |
|---|---|---|
| Tela de título (Continuar, Iniciar, Carregar) | Título com Continuar (mostra fazenda e “salvo há…”), Iniciar jogo, Carregar, Importar saves do 2D, Importar `.faz`, Sair (desktop) | C `00_title_screen`, J `01`, `02`, `52` |
| 3 espaços de save | 3 slots com nome, dia/estação/ano, ouro, mapa e data relativa | T `three_slots_are_independent`, C `01_slots_screen` |
| Criar fazenda com nome | Tela de criação com nome digitado (máx. 24) | T, J `03` (nome digitado no teclado) |
| Apagar save com confirmação | Confirmação “Apagar “X” e todo o progresso?” / “Sim, apagar”; apagar o save em uso volta ao título | T `create_save_load_delete_round_trip`, J `55` (cancelar mantém), `56` (confirmar apaga, verificado reabrindo a pasta; a outra fazenda fica intacta) |
| Trocar de save no jogo | Pausa → “Carregar outro save” (salva antes) | — |
| Salvar manualmente | Botão “Salvar” no HUD e na pausa | J `50` (gravou em disco) |
| Autosave matinal | Troca de dia, a cada 20 s, após cozinhar/desbloquear/criar/decorar/reformar/elevador, ao fechar a janela; web: também ao ocultar/fechar a aba | J `19` (troca de dia), `51` (sair para o menu salva), T `staged_exit_save_keeps_the_latest_state_and_never_revives_a_deleted_farm`, navegador (TEST_REPORT §4) |
| Exportar/importar save | Desktop: `exportados/` e `importar/`; web: download e colar texto | T `import_and_export_keep_progress_in_every_map`, J `54` (`.faz` em `importar/` pelo título) |
| Migração de save antigo | Importação explícita das chaves do 2D (originais intactos) | T `legacy_profile_index_is_parsed`, J `54` (save sem as seções novas abre com valores iniciais), navegador (TEST_REPORT §4) |
| Save corrompido | Fallback para `.bak` com mensagem | T `corrupt_save_falls_back_to_backup_and_reports_errors` |
| Pausa (Esc) | Continuar, Salvar agora, Carregar outro save, Sair para o menu, Som/volume, Salvar e sair | C `48_ui_pause`, J `51` |

## HUD

| Recurso 2D | HD-2D | Verificação |
|---|---|---|
| Nome da fazenda, mapa (andar da mina) | Sim | C `02_farm_morning_hud` |
| Data, estação (ícone), clima (ícone), hora | Sim (ícones gerados por código) | C |
| Ouro + “+Ng amanhã” | Sim | C |
| Energia e água (barras) | Sim | C |
| Níveis de habilidade e pontos | Sim | C |
| Bônus de comida ativo | Sim (aparece só quando ativo) | — |
| Linha da mina (bioma, rochas, profundidade máxima) | Sim (só na mina) | C `31..34_mine_*` |
| Toast e dica contextual | Sim | C |
| Hotbar 1–0 com quantidades, rótulo do item com tier | Sim | C |
| Botões de painel | Mochila I, Habilidades H, Decorar B, Cozinha C, Moradores R, Mapa M, Mina G, Som, Salvar, Menu Esc | C |

## Modais e painéis

| Recurso 2D | HD-2D | Verificação |
|---|---|---|
| Lojas (Armazém, Rancho, Ferraria, Taverna) com abas Comprar/Vender | Sim, mesmos itens e regras (`shop_buy_item`, `shop_buy_animal`, `shop_upgrade_tool`, `shop_sell_slot`) | C `42..45_ui_shop_*`, J `23` (E no balcão + compra por toque), `24` (fechar), `27` (Rancho: adotar galinha) |
| Diálogo com retrato, humor, corações, presentes | Sim (`gift_dialogue_npc`) | C `46_ui_dialogue`, J `33` (tocar a Ann abre o diálogo e ela ensina a Omelete) |
| Resumo da manhã | Modal “Levantar da cama” (não é mais toast) | C `47_ui_morning`, J `18`, `19`, `47` |
| Cozinha | Receitas, ingredientes, bônus (`cook_recipe`) | C `38_ui_kitchen`, J `37` (cozinhar, levar à mão, comer, bônus Vigor) |
| Mochila: inventário (troca de slots), animais, culturas, peixes | Sim (`swap_slots`) | C `35_ui_bag`, J `09`, `37`, `40` (troca de espaços por toque), `53` |
| Habilidades: trilhas, XP, nós, oficina | Sim (`unlock_node`, `craft_recipe`) | C `36_ui_skills`, J `44` (XP até o nível 2), `45` (nó desbloqueado por toque) |
| Decoração e reforma da casa, estilo do telhado | Sim (`buy_decoration`, `upgrade_house`, `set_house_style`) | C `37_ui_decor`, J `38` (compra + telhado), `40` (caminho posto, cena refeita), `54` (reforma 300g) |
| Moradores (corações, presentes favoritos) | Sim | C `39_ui_residents` |
| Mapa ilustrado com posição e “Dormir agora” | Sim (`sleep_now`) | C `40_ui_atlas`, J `18`, `47` |
| Elevador da mina (andar 1 e múltiplos de 5) | Sim (`travel_mine`) | C `41_ui_mine_lift`, J `46`, T `lift_panel_offers_exactly_the_floors_the_core_accepts` |
| Pesca (barra, peixe, tesouro, progresso) | Widget com segurar Espaço/botão esquerdo | C `49_ui_fishing`, J `17` (arremesso e fisgada por toque, minijogo segurando Espaço) |

## Entrada

| Recurso 2D | HD-2D | Verificação |
|---|---|---|
| WASD/setas | Sim; bloqueado sob painéis/modais; zera ao perder foco | J: todas as travessias a pé (`06`, `07`, `11`, `13`, `14`, `16`, `20`–`22`, `25`, `26`, `28`–`32`, `34`, `36`, `39`, `41`, `43`, `48`), `23` (S não move com a loja aberta) |
| Clique esquerdo: usar ferramenta no tile | Sim, só no tile sob o cursor e se alcançável; toque equivale ao clique | J `05` (retícula = tile tocado), `08`/`09` (animal tocado), `10`/`15` (ovos), `12` (cocho), `44` (rochas), `53` (após redimensionar); `18` (toque no mundo bloqueado pelo atlas) |
| Clique direito / E: interagir | Sim | J `23`, `27` (E no balcão) |
| Espaço: ação / fechar resumo e diálogo / pescar | Sim | J `17` (Espaço segura a linha) |
| 1–0 e roda do mouse | Sim (roda bloqueada sobre UI/modais) | J `04` (toque na hotbar não chega ao mundo) |
| I/H/B/C/R/M/G e Esc | Sim (Esc: confirmação > painel > modal > pausa) | J `33` (Esc fecha diálogo), `51` (Esc pausa) |
| — | F2 esconder HUD, F3 overlay de desempenho | — |
| — | Atalhos de dev só com `--dev` | — |
| — | Toque (tablets, navegador) na UI e no mundo | J (toda a jornada usa toques) |

## Mundo

| Recurso 2D | HD-2D | Verificação |
|---|---|---|
| 11 mapas | Todos (ver MAP_COVERAGE.md) | C, B `map_transitions` + soak, T `every_map_builds_in_every_season`, J (os 11 a pé) |
| 100 andares de mina, 4 biomas | Sim, props dinâmicos por andar | C `31..34`, T `every_floor_is_built_mined_and_descended_from_1_to_100`, `biome_palettes_follow_the_core_biome_ranges`, `every_prop_kind_is_drawn_in_every_biome` |
| 4 estações, clima, ciclo dia/noite | Sim | C `03..10`, `16..18`, `30`, J `47` (13 noites, climas variados), `49` (cena de Verão) |
| Animais, NPCs com rotina, culturas, obstáculos, ovos, decorações | Sim (sincronizados com a simulação) | C, J `35` (galinha comprada desenhada na posição da simulação) |
| Sons | SFX sintetizados + ambiência por área; mudo e volume | — |

## Cuidados com animais e plantações

| Recurso 2D | HD-2D | Verificação |
|---|---|---|
| Ordenhar, tosquiar, alimentar na mão | Toque/clique no animal com a ferramenta (age no animal tocado — BUG-25) | J `08`, `09`, T `care_tools_act_on_the_clicked_animal_not_the_nearest_one` |
| Cocho e ovos (pasto e ninho) | Sim | J `10`, `12`, `15` |
| Comprar animal | Rancho | J `27`, `35` |
| Arar, plantar, regar, colher | Sim | J `05`; colheita: T `a_crop_planted_by_clicks_grows_when_watered_and_is_harvested_by_a_click` (mesmo caminho `click_world` do toque) |
