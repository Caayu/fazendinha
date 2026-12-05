# Cobertura de mapas

Todos os mapas são construídos a partir dos tiles do `Game` (colisão, portas e interações vêm do
núcleo). Capturas reais em `evidence/desktop/` (1600×900, executável desktop, Vulkan, RX 7700 XT).

| # | Mapa | Tamanho (tiles) | Construtor | Entradas/saídas verificadas | Capturas |
|---|---|---|---|---|---|
| 1 | Fazenda Vale Verde | 44×32 | `scene/farm.rs` | Porta da casa (8,6), celeiro (30,5), galinheiro (36,5), borda leste → Vila | `02..11`, `50`, jornada `03`–`17`, `20`, `21`, `34`–`36`, `39`–`41`, `48`, `49` |
| 2 | Vila Mineral | 48×34 | `scene/town.rs` | Armazém (10,8), Rancho (10,25), Ferraria (31,8), Taverna (30,25), borda oeste → Fazenda, borda leste → Montanha | `12..18`, `46`, jornada `21`–`34`, `41`, `42`, `46b` |
| 3 | Casa da Fazenda | 16×12 | `scene/interior.rs` | Porta sul → Fazenda; cama e “Dormir agora” | `19`, `20`, `47`, jornada `06`, `07`, `18`–`20`, `36`–`39`, `47`, `48` |
| 4 | Armazém do Jeff | 16×12 | `scene/interior.rs` | Balcão abre a loja 1; porta → Vila | `21`, `42`, jornada `22`–`25` |
| 5 | Rancho do Barley | 16×12 | `scene/interior.rs` | Balcão abre a loja 2 | `22`, `43`, jornada `26`–`28` |
| 6 | Ferraria do Saibara | 16×12 | `scene/interior.rs` | Balcão abre a loja 3 | `23`, `44`, jornada `29`, `30` (entrada e saída a pé) |
| 7 | Taverna do Doug | 16×12 | `scene/interior.rs` | Balcão abre a loja 4 | `24`, `45`, jornada `31`, `32` (entrada e saída a pé) |
| 8 | Celeiro | 16×12 | `scene/interior.rs` | Porta → Fazenda; animais abrigados à noite/chuva | `25`, jornada `11`–`13` |
| 9 | Galinheiro | 16×12 | `scene/interior.rs` | Porta → Fazenda; ovos dinâmicos | `26`, jornada `14`–`16` |
| 10 | Montanha da Mina | 32×26 | `scene/mountain.rs` | Borda oeste → Vila; caverna (28..29, 12..13) → Mina andar 1 | `27..30`, `41`, jornada `42`, `43`, `46`, `46b` |
| 11 | Mina do Vale (100 andares) | 36×26 | `scene/mine.rs` + `actors::sync_mine_props` | Escada → próximo andar; elevador → Montanha; elevador para 1 e múltiplos de 5 | `31..34`, jornada `43`–`46`; teste `every_floor_is_built_mined_and_descended_from_1_to_100` |

## Biomas da mina

| Andares | Bioma | Captura |
|---|---|---|
| 1–25 | Galerias de Musgo | `31_mine_floor_1_moss` |
| 26–50 | Veios de Âmbar | `32_mine_floor_30_amber` |
| 51–75 | Abismo Azul | `33_mine_floor_60_blue` |
| 76–100 | Coração da Montanha | `34_mine_floor_90_heart` |

## Estações, horários e clima

| Variação | Capturas |
|---|---|
| Primavera / Verão / Outono / Inverno (Fazenda) | `02`, `08`, `09`, `10` |
| Outono / Inverno (Vila), Inverno (Montanha) | `17`, `18`, `30` |
| Amanhecer / meio-dia / entardecer / noite | `03`, `04`, `05`, `06`; Vila à noite `16`; Casa à noite `20` |
| Chuva | `07` (e resumo da manhã chuvoso em `47`) |

## Transições

* Jornada no executável real (`evidence/journey/journey.json`), com toques e teclas injetados na
  entrada do Bevy, entra e sai **a pé** dos 7 interiores e atravessa Fazenda → Vila (borda leste),
  Vila → Fazenda (borda oeste), Vila → Montanha (borda leste; teleporte só dentro da Vila, já
  atravessada antes), Montanha → Mina (caverna), Mina → Montanha (elevador) e Montanha → Vila
  (trilha até a borda oeste, passo `46b`), todas pelas regras do núcleo. Todas as ligações entre
  mapas foram atravessadas a pé ou pelo elevador; as escadas entre andares da mina estão no teste
  dos 100 andares.
* Testes de cena: `every_map_builds_in_every_season` (10 mapas × estações) e
  `every_floor_is_built_mined_and_descended_from_1_to_100` (os 100 andares, descidos a pé).
* Benchmark `map_transitions`: troca entre 10 mapas a cada 12 quadros; soak de 10 min com os 10
  mapas e um andar novo da mina por ciclo (ver PERFORMANCE.md).
