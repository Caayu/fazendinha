# 15 · Sistemas de jogo: onde mora cada regra

> Pré-requisitos: [04-SIMULATION](04-SIMULATION.md), [13-SAVE-SYSTEM](13-SAVE-SYSTEM.md), [14-WEBASSEMBLY](14-WEBASSEMBLY.md). Tempo de leitura: ~35 min.

## O que você vai aprender

* Para cada sistema de jogo (calendário, agricultura, animais, pesca, mina, culinária, progressão,
  aldeões, lojas): **o estado**, **a regra principal** e **onde cada frontend a lê**.
* As fórmulas que dão ritmo ao jogo (duração do dia, clima, XP, física da pesca), com unidades.
* Onde cada item do roadmap se encaixaria no código atual e o que teria de mudar.

## Onde isso está no código

| Sistema | Regras | Tipos e tabelas |
|---|---|---|
| Relógio, estações, clima | [src/world/tick.rs](../../src/world/tick.rs) (`tick`), [src/world/calendar.rs](../../src/world/calendar.rs) (`advance_day`) | `Season`, `Weather` em [src/types.rs](../../src/types.rs) |
| Agricultura | [src/world/farming.rs](../../src/world/farming.rs), [src/world/actions.rs](../../src/world/actions.rs) | `CropDef`, `CROPS`, `FarmPlot` |
| Animais | [src/world/livestock.rs](../../src/world/livestock.rs) | `Animal`, `AnimalKind` |
| Pesca | [src/world/fishing.rs](../../src/world/fishing.rs) | `FishingState`, `FishingMode`, `FISHES` |
| Mina | [src/mine.rs](../../src/mine.rs) | `MINE_W`, `MINE_H`, `MINE_FLOORS`, tiles 41..=51 |
| Culinária | [src/cooking.rs](../../src/cooking.rs) | `COOKING_RECIPES`, `BUFF_*` |
| Progressão | [src/progression.rs](../../src/progression.rs) | `SKILL_*`, `NODE_*`, `NODES`, `RECIPES` |
| Aldeões | [src/npcs.rs](../../src/npcs.rs), [src/world/villagers.rs](../../src/world/villagers.rs) | `NpcState`, `NPCS`, `RelationStatus` |
| Lojas e comandos | [src/commands.rs](../../src/commands.rs) | `item_buy_price`, `tool_upgrade_cost`, `ANIMAL_CAPACITY` |

Todos esses arquivos são `impl Game` sobre o mesmo struct
([ADR 0001](../adr/0001-simulacao-unica-compartilhada.md)). Os dois frontends leem o resultado de
jeitos diferentes: o **2D** recebe o JSON de `build_ui_json` a cada 0,12 s, consulta getters como
`fishing_mode` a cada quadro e desenha o mundo com `render_frame`
([14-WEBASSEMBLY](14-WEBASSEMBLY.md)); o **HD-2D** lê `sim.game` direto nos sistemas `sync_*` de
`crates/cozy_hd2d/src/actors.rs`, no HUD (`ui/hud.rs::update_hud`), na luz
(`lighting.rs::update_lighting`) e nas telas (`ui/screens.rs`, que só se redesenham quando
`signature`, um hash de campos do `Game`, muda).

## 1. Relógio, estações e clima

**Estado:** `minutes` (360 = 06:00), `day` (1..=14), `season`, `year`, `weather`.
**Regra:** com nenhum modal aberto, `Game::tick` avança o relógio e, a cada hora cheia, refaz a
agenda dos aldeões:

```rust
            let prev_hour = (self.minutes as u32) / 60;
            self.minutes += dt * 7.0;
            self.buff_minutes = (self.buff_minutes - dt * 7.0).max(0.0);
            if self.buff_minutes == 0.0 { self.buff_kind = BUFF_NONE; }
            let new_hour = (self.minutes as u32) / 60;
            if new_hour != prev_hour {
                self.update_npc_schedules();
            }
```

```text
1 s real = 7 min de jogo        dia jogável: 06:00 (360) → 02:00 (1560) = 1200 min
duração do dia = 1200 / 7 ≈ 171,4 s reais (≈ 2,9 min)       ano = 4 estações × 14 dias = 56 dias
```

Em 1560 o jogador desmaia: a pesca volta a `Idle` e `advance_day(true)` roda (dormir chama
`advance_day(false)`). A virada do dia, em ordem: limpa o bônus de comida, paga a caixa de envio
(`pending_shipping_gold`), avança dia/estação/ano, sorteia o clima, faz as plantas crescerem, põe
mato e flores em 5 tentativas, resolve os animais, zera os "hoje" dos aldeões, o cônjuge pode dar
um omelete (50%), e acorda o jogador às 06:00 na casa com energia cheia (3/4 se desmaiou). O clima:

```text
wr = rand % 100      wr < 58 → Sunny (58%)    58 ≤ wr < 80 → Breezy (22%)    wr ≥ 80 → Rainy (20%)
```

**2D lê:** `day`, `season`, `weather`, `hour`, `minutes`, `morning` no JSON. **HD-2D lê:**
`update_hud` (data e clima), `update_lighting` (`game.minutes`, `game.season`, chuva), `sync_weather`
(gotas) e a chave de cena (`SceneKey`) que inclui a estação.

## 2. Agricultura

**Estado:** `farm_plots: Vec<FarmPlot>` (um por tile da fazenda, 44 × 32), `water_charges`,
`tool_levels`. Cada cultura é uma linha da tabela `CROPS` ([src/types.rs](../../src/types.rs)):

```rust
    CropDef {
        kind: CropKind::Turnip,
        name: "Nabo",
        seed_name: "Semente de Nabo",
        days_to_grow: 3,
        regrow_days: 0,
        harvest_min: 1,
        harvest_max: 1,
        seed_price: 20,
        sell_price: 60,
        best_season: Season::Primavera,
        energy_restore: 15,
        desc: "Clássico da Primavera! Cresce em apenas 3 dias.",
    },
```

**Regra:** uma planta só cresce na noite em que estava regada; a rega é refeita para o dia
seguinte com o clima novo (chuva molha todo canteiro arado), e depois os irrigadores regam os
vizinhos:

```rust
        let mut ripe_count = 0u32;
        for idx in 0..(FARM_W * FARM_H) {
            let p = &mut self.farm_plots[idx];
            if p.has_crop {
                if p.watered {
                    if let Some(ck) = CropKind::from_u8(p.crop) {
                        let def = ck.def();
                        if !p.harvest_ready {
                            p.days_grown = p.days_grown.saturating_add(1);
                            if p.days_grown >= def.days_to_grow {
                                p.harvest_ready = true;
                            }
                        }
                    }
                }
                if p.harvest_ready {
                    ripe_count += 1;
                }
            }
            p.watered = self.weather == Weather::Rainy && p.tilled;
        }
        self.water_with_sprinklers();
```

A colheita (`try_harvest_or_pickup` em `farming.rs`) e o preço de venda (`item_sell_price`):

```text
qty   = harvest_min + rand % (harvest_max − harvest_min + 1)
        + [nó HARVEST_HANDS] + [espantalho a até 3 tiles] + [bônus BUFF_HARVEST]     ([x] = 0 ou 1)
XP    = 14 + 4 · qty        (SKILL_FARMING)
preço = sell_price · 130 / 100  se best_season == estação atual, senão sell_price   (ouro)
```

Cultura que rebrota volta para `days_grown = days_to_grow − regrow_days`. A estação **não**
impede o crescimento: `best_season` só muda o preço (NEXT_TASKS #17 pede uma decisão sobre isso).
Ferramentas: `use_active_item` (`actions.rs`) decide o que o clique faz; usar uma ferramenta gasta 2
de energia (1 com o bônus de vigor ou com a foice), e `compute_tool_area` dá a área por nível
(linha de 3, 3×2, 3×3).

**2D lê:** `inv`, `energy`, `water`, `toolLevels`; os canteiros são desenhados por `render_frame`.
**HD-2D lê:** `sync_plots` (canteiros e estação), `sync_meadow` (capim e flores), `sync_placed`
(espantalhos, irrigadores, decoração).

## 3. Animais

**Estado:** `animals: Vec<Animal>` (tipo, afeição 0..=500, `fed_today`, `petted_today`,
`product_ready`, `wool_days`), `trough_feed` (porções no cocho), `coop_eggs`.
**Regra diurna** (`livestock.rs`): carinho +35 uma vez por dia (`pet_animal`), ração na mão +25
(`hand_feed_animal`), ordenhar +15 (leite dourado com afeição ≥ 350), tosquiar +20 (lã de novo em
3 noites); abastecer
o cocho dá +3 porções e, na hora, cada animal com fome come uma delas; com chuva ou depois de
1110 min os animais ficam dentro (`sync_animal_locations`).

**Regra do cocho: uma porção alimenta um animal por um dia** (AUD-07). Em `advance_day`:

```rust
        for i in 0..self.animals.len() {
            let mut fed = self.animals[i].fed_today;
            if !fed && self.trough_feed > 0 {
                self.trough_feed -= 1;
                fed = true;
            }
            // ... se `fed`: afeição e produto ...
        }
        // Manhã: o cocho serve o dia novo, uma porção por animal, na ordem da lista.
        for a in self.animals.iter_mut() {
            a.fed_today = self.trough_feed > 0;
            if a.fed_today {
                self.trough_feed -= 1;
            }
        }
```

Se `fed`, a afeição sobe 10 (teto 500) e o animal produz: galinha põe ovo num ninho livre da
linha y = 3 (ou na mochila; se nada couber, o resumo da manhã avisa quantos se perderam), vaca
fica com leite pronto, ovelha desconta `wool_days`. Invariante: **toda vez que `fed_today` vira
verdadeiro pelo cocho, `trough_feed` desce 1**. Com 3 animais e as 6 porções do começo, o cocho
esvazia em duas manhãs.

Por que mudou: o código herdado do primeiro commit do 2D fazia só
`self.animals[i].fed_today = self.trough_feed > 0;` na manhã, sem descontar. Como o animal
amanhecia "alimentado", a noite nunca descontava porção: com qualquer ração no cocho, ele não
esvaziava nunca. O ritmo exato (servir de manhã ou só à noite, se abastecer alimenta todos) é uma
decisão de equilíbrio em aberto (BUG_REGISTRY, D-1); o teste
`the_trough_spends_one_portion_per_animal_per_day` fixa a regra atual.

**2D lê:** `animals` e `trough` no JSON. **HD-2D lê:** `sync_animals`, `sync_coop_eggs`. O
movimento compartilhado com aldeões (desvio, zonas livres) mora em
[src/traffic.rs](../../src/traffic.rs) (`ZONES`, `Traffic`, `Yield`).

## 4. Pesca

**Estado:** `fishing: FishingState` (não salvo, [13-SAVE-SYSTEM](13-SAVE-SYSTEM.md)), com
`FishingMode` `Idle → WaitingBite → BiteAlert → Reeling`. **Regra:** lançar custa 4 de energia (3
com vigor); a mordida vem em 1,1 a 2,4 s; há 1,65 s para reagir; a espécie depende de lugar, hora e
clima. No minijogo, a barra é um corpo com impulso e atrito (posições em "colunas", 0..1):

```text
v ← v + (segurando ? +2,65 : −2,25) · dt        v ← v · max(0, 1 − 3·dt)        pos ← pos + v · dt
velocidade terminal ≈ a / 3:  subindo ≈ 0,88 coluna/s,  caindo ≈ 0,75 coluna/s
bar_size = 0,30  (0,39 com STEADY_HAND; +0,10 com BUFF_FISHING)
```

E o progresso, com 0,03 de folga em cada ponta da barra:

```rust
                let fpos = self.fishing.fish_pos;
                let b0 = self.fishing.bar_pos - 0.03;
                let b1 = self.fishing.bar_pos + self.fishing.bar_size + 0.03;
                if fpos >= b0 && fpos <= b1 {
                    self.fishing.progress = (self.fishing.progress + 0.32 * dt).min(1.0);
                } else {
                    self.fishing.progress = (self.fishing.progress - 0.15 * dt).max(0.0);
                }
```

```text
progress começa em 0,36:  captura mínima = (1 − 0,36) / 0,32 = 2,0 s;  fuga mínima = 0,36 / 0,15 = 2,4 s
XP da captura = 20 + 30 · difficulty      baú (35%, 60% com TREASURE_HUNTER): +95 ouro e 2 minérios
```

**2D lê:** os getters `fishing_mode`, `fishing_bar_pos`, `fishing_progress`… em `syncFishingWidget`
(que repete a folga de 0,03 só para pintar a barra). **HD-2D lê:** `sync_fishing` (boia e linha) e
`update_fishing_widget` (barra, quando `mode == Reeling`).

## 5. Mina

**Estado:** `mine_floor`, `mine_deepest`, `mine_broken`, `mine_seed`, `mine_chests` (um bit por baú
de 10 em 10 andares), `mine_tiles`/`mine_damage` (36 × 26). **Regra:** `enter_mine_floor` sorteia
`mine_seed` e `generate_mine_floor` monta o andar com um hash por tile
([11-PROCEDURAL-GENERATION](11-PROCEDURAL-GENERATION.md)):

```text
h = mix(seed ^ andar·0x9e3779b9 ^ x·0x85ebca6b ^ y·0xc2b2ae35)      roll = h % 100
roll < 13 → ROCK   < 20 → ORE_VEIN   < 23 → GEM_VEIN (andar ≥ 12)   < 25 → CRYSTAL_VEIN (andar ≥ 45)
roll == 99 → MUSHROOM                senão → CAVE_FLOOR    (fora das áreas protegidas e paredes)
```

A escada abre com `mine_stairs_needed()` rochas quebradas (7; 4 com `NODE_MOUNTAIN_ECHO`); o
elevador (`travel_mine`) vai ao andar 1 ou a múltiplos de 5 até `mine_deepest`. `mine_hit` compara a
força da picareta (1 + [nível ≥ 3] + [nível ≥ 5]) com a dureza do bloco e dá 6 XP por rocha, 12 por
veio. **2D lê:** `mineFloor`, `mineDeepest`, `mineBroken`, `mineNeeded`, `mineBiome`. **HD-2D lê:**
`sync_mine_props` e a linha da mina em `update_hud`.

## 6. Culinária

**Estado:** `recipe_unlocks` (bits), `buff_kind`, `buff_minutes`, `kitchen_open`. **Regra:** cada
receita de `COOKING_RECIPES` tem um professor e um mínimo de corações; conversar ensina a primeira
que couber:

```rust
    pub fn teach_recipe_from_npc(&mut self, npc: usize) -> Option<usize> {
        let hearts = self.npcs[npc].points / 100;
        let idx = COOKING_RECIPES.iter().enumerate().find(|(i, r)|
            r.teacher == npc && hearts >= r.hearts && self.recipe_unlocks & (1 << i) == 0
        ).map(|(i, _)| i)?;
        self.recipe_unlocks |= 1 << idx;
        Some(idx)
    }
```

`cook_recipe` só funciona na casa da fazenda, desfaz o consumo se o prato não couber na mochila e dá
+20 XP de Culinária. O prato ativa um bônus de 180 min de jogo (≈ 26 s reais); `buff_active(kind)`
é a pergunta que agricultura, pesca, mina e movimento fazem. **2D lê:** `cookingRecipes`,
`recipeUnlocks`, `buffKind`, `buffMinutes`, `kitchenOpen`. **HD-2D lê:** a tela da cozinha em
`ui/screens.rs` (que importa `COOKING_RECIPES`).

## 7. Progressão e árvore de habilidades

**Estado:** `skill_xp: [u32; SKILL_COUNT]` (4: Cultivo, Pesca, Culinária, Mineração = `SKILL_FARMING`..
`SKILL_MINING`), `skill_points`, `skill_unlocks: u16` (um bit por nó de `NODES`, 11 nós),
`structures`, `decorations`, `house_level`, `house_style`.

```text
xp_for_level(L) = 25 · (L − 1) · L         L2 = 50, L3 = 150, L5 = 500, L10 = 2250 XP
cada nível ganho = 1 ponto  →  no máximo 4 habilidades × 9 níveis = 36 pontos
```

`unlock_node` só gasta o ponto se tudo bater:

```rust
        let Some(def) = NODES.get(node) else { return false; };
        if self.has_node(node) || self.skill_points == 0 || self.skill_level(def.skill) < def.level
            || def.prerequisite.is_some_and(|prereq| !self.has_node(prereq)) {
            self.push_sfx(SFX_ERROR);
            return false;
        }
        self.skill_points -= 1;
        self.skill_unlocks |= 1 << node;
```

`craft_recipe` fabrica `RECIPES` (espantalho, irrigador, irrigador plus); `place_structure` aceita
até 64 estruturas fora do pasto (x 26..=40, y 3..=13); `upgrade_house` custa 300 e 800 de ouro.
**2D lê:** `skills`, `skillNodes`, `skillPoints`, `recipes`, `houseLevel`. **HD-2D lê:** a árvore e
a fabricação em `ui/screens.rs` (importa `NODES`, `RECIPES`, `xp_for_level`) e `sync_placed`.

## 8. Aldeões e amizade

**Estado:** `npcs: [NpcState; NPC_COUNT]` (9; `points` 0..=1000, corações = `points / 100`, `status`,
`heart_events_seen`, `talked_today`, `gifted_today`, posição), `married_to`. Os 5 primeiros são
pretendentes (`ROMANCE_COUNT`); 5..8 são lojistas. **Regra:** conversar dá +25 uma vez por dia:

```rust
    pub fn talk_to_npc(&mut self, nid: usize) {
        if nid >= NPC_COUNT {
            return;
        }
        if !self.npcs[nid].talked_today {
            self.npcs[nid].talked_today = true;
            self.npcs[nid].points = (self.npcs[nid].points + 25).min(1000);
        }
```

Presentes (um por dia): `evaluate_gift` em `npcs.rs` devolve 85/50/25 por faixa de gosto, 55 para
peixe e 100 para o peixe rei; Buquê com 6+ corações vira namoro (+100), Pena Azul com 8+ vira
casamento. `get_dialogue` dispara eventos em 2/4/6/8 corações. `update_npc_schedules` põe lojistas
no balcão, aldeões na Taverna/Rancho à noite ou na chuva, e o cônjuge em casa antes das 9 e depois
das 20. **2D lê:** `npcs`, `dialogueText`, `dialogueNpc`. **HD-2D lê:** `sync_npcs` e o diálogo em
`ui/screens.rs`.

## 9. Lojas e comandos

**Estado:** `gold`, `inv` (24 espaços), `active_shop`, `pending_shipping_gold`. **Regra:**
`commands.rs` é a porta de entrada dos frontends: `press_interact`, `press_action`, `click_world`,
`click_target` (alcance de 2 tiles, 4 com a vara) e as compras. Preços: `item_buy_price` (sementes
vêm de `CROPS`), animais 450/950/800 até `ANIMAL_CAPACITY = 14`, e melhorias de ferramenta:

```rust
pub fn tool_upgrade_cost(next_tier: u8) -> (u32, u16, &'static str) {
    match next_tier {
        2 => (300, 2, "Cobre (Área 1x3)"),
        3 => (650, 4, "Prata (Área 3x2)"),
        4 => (1200, 6, "Ouro (Área 3x3)"),
        5 => (2200, 8, "Mithril (Mestre 3x3)"),
        _ => (0, 0, "Máximo"),
    }
}
```

Vender na loja (`shop_sell_slot`) paga na hora; a caixa de envio (`ship_selected_item`) paga na
virada do dia. Enquanto `modal_open()` for verdadeiro (loja, diálogo, cozinha ou resumo da manhã),
o relógio e o jogador ficam parados. **2D lê:** `activeShop`, `gold`, `pendingGold`, `inv`.
**HD-2D lê:** as lojas de `ui/screens.rs`, que montam o catálogo próprio e chamam
`item_buy_price` e `tool_upgrade_cost`.

## Pontos de extensão para o roadmap

O documento de roadmap não está versionado no repositório; os nomes abaixo aparecem nos ADRs.
Cada linha aponta onde o item se encaixaria **hoje** e o que o código atual impõe, sem propor
implementação.

| Item | Onde se encaixa | O que teria de mudar ou respeitar |
|---|---|---|
| Game Feel & Interaction | HD-2D: `sim.rs`, `ImpactGate`, animação; núcleo: fila de SFX, `swing_timer` | D-22 (animação lê eventos que a simulação já produz) e D-28 (um comando, um impacto); campos novos no `Game` só se a regra mudar |
| Living Agriculture | `CropDef`/`CROPS`, laço de crescimento em `advance_day`, `FarmPlot` | crescimento hoje ignora a estação (NEXT_TASKS #17); a leitura de `PLOTS` exige **exatamente** 7 valores por entrada (`subfields`), então um campo novo de canteiro pede que a versão nova aceite 7 ou 8, ou uma seção nova; tiles novos no catálogo ([ADR 0004](../adr/0004-tiles-u8-em-grids-planos.md)) |
| Production Chains | `RECIPES`/`craft_recipe`, `PlacedStructure`, `COOKING_RECIPES` | `STRUCTS` exige exatamente 3 valores por entrada: estado de máquina pede seção nova ou `FAZ2` ([ADR 0006](../adr/0006-formato-de-save-faz1.md)); entradas e saídas de máquina devem passar por `add_items`/`can_add_all` (tudo ou nada, AUD-03) para nunca consumir sem ter onde pôr o resultado; eventos tipados no `Game` ([ADR 0001](../adr/0001-simulacao-unica-compartilhada.md)) |
| Farm Builder | `place_structure`, `PlacedDecoration`, `tiles.rs` | limites 64/160; o pasto é uma regra só (`world::in_pasture`), mas a cerca é traçada em `build_farm_map` com as mesmas medidas: mover o pasto pede mudar os dois; objetos altos esbarram na falta de ordenação por profundidade do 2D (AUD-17, etapa `render_entities`); plataformas de altura quebram o picking em y = 0 ([ADR 0005](../adr/0005-picking-raio-plano-y0.md)) |
| Animal Life | `livestock.rs`, `Animal`, `traffic.rs` | `ANIMAL_CAPACITY`, a regra do cocho (seção 3, decisão D-1 em aberto), ração na mão sem limite (D-2), `petted_today` não salvo; a leitura de `ANIMALS` confere a quantidade de valores por entrada, então campos novos pedem a mesma regra "aceitar os dois tamanhos" |
| Living Economy | `item_sell_price`, `item_buy_price`, `ship_selected_item`, `house_upgrade_price`, `tool_tier_label` | preços são funções puras sem estado; `total_earned` não é salvo (D-4); o HD-2D já lê preços e limites do núcleo, mas `web/app.js` copia tabelas (`CROP_CATALOG`, custos de ferramenta, `TIER_LABELS`) porque a ponte WASM não exporta tabelas: preço dinâmico exige essa ponte antes |
| Living Ecosystem | forrageio em `advance_day`, `obstacle::*`, `sync_critters` | eventos de domínio pedem a fila tipada do ADR 0001 |
| Discovery & Exploration | `MapId` (11 mapas), `warps.rs`, `mine.rs` | `MapId::from_u8` transforma valor desconhecido em `Coop`: mapa novo exige versão nova dos dois lados; terreno elevado, ADR 0005 |
| Mastery & Automation | `NODES`, `skill_unlocks: u16`, `water_with_sprinklers` | `u16` comporta 16 nós (11 usados); o import corta pontos em `.min(36)` e mascara bits |
| Living Village | `npcs.rs`, `update_npc_schedules`, `traffic.rs` | `NPC_COUNT` fixo em arrays; `heart_events_seen: u8`; arte gerada por código ([ADR 0008](../adr/0008-arte-e-audio-gerados-por-codigo.md)) |
| Longevity & Balance | `xp_for_level`, `CROPS`, `tool_upgrade_cost`, `FISHES` | tabelas `const` fáceis de ajustar; `CROP_CATALOG` em `app.js` copia `CROPS` à mão |
| Narrative & Identity | `get_dialogue`, eventos de coração, `morning_summary` | o nome da fazenda mora no índice de perfis, não no save; o `FAZ1` não escapa texto livre |

## Armadilhas e decisões

* **Duplicação no frontend 2D.** `CROP_CATALOG` em `web/app.js` repete preços e dias de `CROPS`,
  `TIER_LABELS` repete `tool_tier_label` e `syncFishingWidget` repete a folga de 0,03. Mudar a
  regra no Rust não muda esses textos. O HD-2D, que chama o núcleo direto, já lê do núcleo
  (AUD-15).
* **Mochila cheia é recusa, não perda.** Toda ação que rende item valida antes (`can_add`,
  `add_items` tudo-ou-nada) e não acontece sem espaço; um sistema novo que rende item deve seguir
  o mesmo padrão "valida, depois efetiva".
* **Relógio para em modal.** Com uma loja aberta, `tick` não avança `minutes`: um teste que abre a
  loja e espera o tempo passar não vê nada mudar.
* **Ordem da virada do dia importa:** o clima é sorteado antes da rega para amanhã; os animais
  rodam depois das plantas.

## Exercícios (opcionais)

1. **Dia mais rápido.** Em `tick.rs`, troque os dois `dt * 7.0` por `dt * 14.0`, rode
   `npm run build` e `npm start`: o relógio do HUD anda duas vezes mais rápido e o dia dura ≈ 86 s.
   Desfaça voltando para `7.0` e rode `npm run build` de novo.
2. **Mais chuva.** Em `advance_day`, troque `wr < 80` por `wr < 40`: a chuva passa a 60%; durma
   alguns dias e veja os canteiros amanhecerem regados. Desfaça voltando para `80`.
3. **Nabo de 1 dia.** Em `CROPS`, mude `days_to_grow: 3` do nabo para `1`: plante, regue e durma;
   amanhece pronto. A loja do 2D continua dizendo "3 dias" (`CROP_CATALOG`). Desfaça voltando o `3`.
4. **Escada barata.** Em `mine_stairs_needed`, troque `7` por `1`: uma rocha basta para abrir a
   escada. Desfaça voltando o `7`.
5. **Curva de XP.** Em `xp_for_level`, troque `25` por `10` e rode `cargo test`:
   `levels_award_points_and_prerequisites_guard_unlocks` falha (49 XP já seria nível 2), mostrando
   quem depende da curva. Desfaça voltando o `25`.

## Próxima leitura

[16-ARCHITECTURAL-PATTERNS](16-ARCHITECTURAL-PATTERNS.md): os padrões que se repetem por trás
desses sistemas (estado único, comandos, tabelas `const`, snapshot e rollback).
